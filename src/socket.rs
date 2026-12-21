//! HTTP over a unix socket: a `ureq` transport.
//!
//! Every connection of an agent built here goes to its one socket path. The
//! host in a request's URL names nothing: no request can leave the socket.
//! `ureq`'s transport traits are outside its semver promise, so `Cargo.toml`
//! pins the exact version.

use std::io::{Read, Write};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use socket2::{Domain, SockAddr, Socket, Type};
use ureq::config::Config;
use ureq::unversioned::resolver::DefaultResolver;
use ureq::unversioned::transport::{
    Buffers, ConnectionDetails, Connector, LazyBuffers, NextTimeout, Transport,
};
use ureq::{Agent, Error};

/// An agent whose requests all go to the socket at `path`. `config` must set no
/// proxy: a proxy would change the request lines the runtime receives.
pub(crate) fn agent(path: &Path, config: Config) -> Agent {
    let connector = SocketConnector {
        path: path.to_path_buf(),
    };
    Agent::with_parts(config, connector, DefaultResolver::default())
}

#[derive(Debug)]
struct SocketConnector {
    path: PathBuf,
}

/// The time left for one blocking call, or the timeout error if none is left.
fn remaining(timeout: NextTimeout) -> Result<Option<Duration>, Error> {
    if timeout.after.is_zero() {
        return Err(Error::Timeout(timeout.reason));
    }
    Ok(timeout.not_zero().map(|left| *left))
}

impl<In: Transport> Connector<In> for SocketConnector {
    type Out = SocketTransport;

    fn connect(
        &self,
        details: &ConnectionDetails,
        _chained: Option<In>,
    ) -> Result<Option<Self::Out>, Error> {
        // `socket2` takes a path with a NUL and connects to the part before
        // it; `std` refuses one.
        std::os::unix::net::SocketAddr::from_pathname(&self.path)?;
        let socket = Socket::new(Domain::UNIX, Type::STREAM, None)?;
        // On a socket whose accept queue is full, connect waits; the send
        // timeout bounds that wait. `std` cannot set it before connecting.
        socket.set_write_timeout(remaining(details.timeout)?)?;
        socket.connect(&SockAddr::unix(&self.path)?)?;
        let config = details.config;
        Ok(Some(SocketTransport {
            stream: UnixStream::from(OwnedFd::from(socket)),
            buffers: LazyBuffers::new(config.input_buffer_size(), config.output_buffer_size()),
        }))
    }
}

struct SocketTransport {
    stream: UnixStream,
    buffers: LazyBuffers,
}

impl std::fmt::Debug for SocketTransport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SocketTransport")
    }
}

impl Transport for SocketTransport {
    fn buffers(&mut self) -> &mut dyn Buffers {
        &mut self.buffers
    }

    fn transmit_output(&mut self, amount: usize, timeout: NextTimeout) -> Result<(), Error> {
        self.stream
            .set_write_timeout(remaining(timeout.for_write())?)?;
        self.stream.write_all(&self.buffers.output()[..amount])?;
        Ok(())
    }

    fn await_input(&mut self, timeout: NextTimeout) -> Result<bool, Error> {
        self.stream
            .set_read_timeout(remaining(timeout.for_read())?)?;
        let amount = self.stream.read(self.buffers.input_append_buf())?;
        self.buffers.input_appended(amount);
        Ok(amount > 0)
    }

    /// Never reused: each request connects anew.
    fn is_open(&mut self) -> bool {
        false
    }
}
