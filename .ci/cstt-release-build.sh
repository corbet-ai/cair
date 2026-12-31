#!/usr/bin/env bash
# The file of a cstt release, made by the release run (`cidr release build`; the tests ran on the commit): the program `cstt` with
# transcribe.cpp inside, for graphics cards (Vulkan) and the processor, named cstt-v<version>-x86_64-unknown-linux-gnu.
#
# Not static like `cair` and `cdcs`: the driver of a graphics card is a library of the system it runs on and is loaded into the
# program, and a static program can load none. So it needs that system's glibc, C++ library and Vulkan loader (docs/BUILDS.md); the
# script fails on any other library, on a newer glibc than stated below, and on a path of the build machine.
#
# The engine is compiled for x86-64-v3, never for the processor of the build machine; the Rust code stays plain x86-64, so that the
# program can say on an older processor why it does not run (src/bin/cstt.rs, check_processor). Compilers and headers come from the
# nixpkgs that .ci/cair-release-build.sh pins, for the reason given there.
set -euo pipefail
umask 022
: "${CIDR_RELEASE_DIR:?run by cidr release build}"
: "${CIDR_RELEASE_VERSION:?run by cidr release build}"
[ "${CIDR_RELEASE_PROGRAM:?run by cidr release build}" = cstt ] || { echo "this script builds cstt, not $CIDR_RELEASE_PROGRAM" >&2; exit 1; }
target=x86_64-unknown-linux-gnu
# The newest glibc a system may be asked for. A new pin of nixpkgs can raise what the file needs: then this line and docs/BUILDS.md.
glibc_at_most=2.39
nixpkgs="github:NixOS/nixpkgs/b7c2ada94fe99c15b0dbcf4d11fd7850b957a436?narHash=sha256-IItrdb7Puk05RqOBWZYFC5X6Wl1sJmCfh5MWVHw5iMM="
root=$(git rev-parse --show-toplevel)
grep -q -F "$nixpkgs" "$root/.ci/cair-release-build.sh" || { echo "the two release scripts pin different nixpkgs" >&2; exit 1; }
work=$(realpath "$(mktemp -d)")
trap 'rm -rf "$work"' EXIT
git -C "$root" archive HEAD | tar -x -C "$work"
cd "$work"
export CARGO_TARGET_DIR="$work/target"
# The same commit gives the same bytes on any machine: no cache, no wrapper, no increments, no flags from outside.
export RUSTC_WRAPPER='' RUSTC_WORKSPACE_WRAPPER='' CARGO_BUILD_RUSTC_WRAPPER='' CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER='' CARGO_INCREMENTAL=0
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS TRANSCRIBE_DIR
# The sources first: only then does every directory exist whose path is mapped below.
cargo fetch --locked --target "$target"
package_id=$(cargo pkgid --locked -p cstt-gguf)
[ "${package_id##*[#@]}" = "$CIDR_RELEASE_VERSION" ] || { echo "cstt-gguf does not have version $CIDR_RELEASE_VERSION in its Cargo.toml" >&2; exit 1; }

# The store path of one output of the pinned nixpkgs.
pinned() {
  nix --extra-experimental-features 'nix-command flakes' build --no-link --print-out-paths "$nixpkgs#$1" \
    || { echo "the pinned $1 could not be obtained" >&2; return 1; }
}
cc=$(pinned 'stdenv.cc^out')
cmake=$(pinned 'cmake^out')
make=$(pinned 'gnumake^out')
glslc=$(pinned 'shaderc^bin')/bin/glslc
vulkan=$(pinned 'vulkan-loader^out')
vulkan_headers=$(pinned 'vulkan-headers^out')
spirv_headers=$(pinned 'spirv-headers^out')
readelf=$(pinned 'binutils-unwrapped^out')/bin/readelf

sysroot=$(realpath "$(rustc --print sysroot)")
cargo_home=$(realpath "${CARGO_HOME:-$HOME/.cargo}")
export CARGO_HOME=$cargo_home
# Paths of this machine end up in panic messages and C objects: each is mapped to a neutral one, and none may be left.
remap=(--remap-path-prefix="$work=/src" --remap-path-prefix="$sysroot=/rustc")
for src in "$cargo_home"/registry/src/*/ "$cargo_home"/git/checkouts/; do
  [ -d "$src" ] && remap+=(--remap-path-prefix="${src%/}=/cargo")
done
private=(-e "$work" -e "$cargo_home" -e "$sysroot" -e /nix/store/)
if [ -n "${HOME-}" ]; then
  for home in "$HOME" "$(realpath -m "$HOME")"; do
    [ -z "${home%/}" ] || private+=(-e "${home%/}/")
  done
fi

# The shell of the checks (.ci/check-shell.nix) puts its own libraries into whatever is compiled and linked in it: search paths of
# the linker, of the compiler, of cmake. They made a program that looks for its libraries in the store of the build machine. All of it
# goes, not only what is known today, and here: the calls of `nix` above need some of it.
unset "${!NIX_@}" "${!CMAKE_@}" "${!LD_@}" "${!PKG_CONFIG_@}" LIBRARY_PATH CPATH C_INCLUDE_PATH CPLUS_INCLUDE_PATH
unset CC CXX AR NM RANLIB CFLAGS CXXFLAGS LDFLAGS
export PATH="$cmake/bin:$make/bin:$PATH"
export CC_x86_64_unknown_linux_gnu="$cc/bin/gcc" CXX_x86_64_unknown_linux_gnu="$cc/bin/g++"
export CFLAGS_x86_64_unknown_linux_gnu="-ffile-prefix-map=$work=/src -ffile-prefix-map=$cargo_home=/cargo"
export CXXFLAGS_x86_64_unknown_linux_gnu="$CFLAGS_x86_64_unknown_linux_gnu"
export CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER="$cc/bin/gcc"
# The compiler of nixpkgs makes programs that start with the loader and the libraries of its own store: here with those of the system.
export NIX_DONT_SET_RPATH_x86_64_unknown_linux_gnu=1
export CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS="-C strip=symbols -C link-arg=-Wl,--dynamic-linker=/lib64/ld-linux-x86-64.so.2 -L native=$vulkan/lib ${remap[*]}"
export TRANSCRIBE_CMAKE_ARGS="-DGGML_CCACHE=OFF -DGGML_NATIVE=OFF -DGGML_SSE42=ON -DGGML_AVX=ON -DGGML_AVX2=ON -DGGML_BMI2=ON -DGGML_FMA=ON -DGGML_F16C=ON -DGGML_AVX512=OFF"
TRANSCRIBE_CMAKE_ARGS+=" -DVulkan_INCLUDE_DIR=$vulkan_headers/include -DVulkan_LIBRARY=$vulkan/lib/libvulkan.so -DVulkan_GLSLC_EXECUTABLE=$glslc"
TRANSCRIBE_CMAKE_ARGS+=" -DCMAKE_PREFIX_PATH=$spirv_headers;$vulkan_headers"
export CSTT_CPU_LEVEL=x86-64-v3

rustc -vV >&2
# The engine makes a program for its own build and starts it (vulkan-shaders-gen): its C++ library is found here. A path that is only
# named for starting programs leaves nothing in the file.
cxx_library=$(dirname "$("$cc/bin/g++" -print-file-name=libstdc++.so.6)")
LD_LIBRARY_PATH=$cxx_library cargo build --locked --release -p cstt-gguf --bin cstt --features download,vulkan --target "$target"

out="$CIDR_RELEASE_DIR/cstt-v${CIDR_RELEASE_VERSION}-$target"
mkdir -p "$CIDR_RELEASE_DIR"
install -m 0755 "$CARGO_TARGET_DIR/$target/release/cstt" "$out"

dynamic=$("$readelf" -dW "$out")
foreign=$(sed -n 's/.*(NEEDED).*\[\(.*\)\]/\1/p' <<<"$dynamic" \
  | grep -v -x -E 'libc\.so\.6|libm\.so\.6|libgcc_s\.so\.1|libstdc\+\+\.so\.6|libvulkan\.so\.1|ld-linux-x86-64\.so\.2' || true)
[ -z "$foreign" ] || { echo "cstt needs libraries it must not need: $foreign" >&2; exit 1; }
if grep -E 'R(UN)?PATH' <<<"$dynamic" >&2; then echo "cstt looks for its libraries on the build machine" >&2; exit 1; fi
"$readelf" -lW "$out" | grep -q -F '[Requesting program interpreter: /lib64/ld-linux-x86-64.so.2]' || { echo "cstt does not start with the system's loader" >&2; exit 1; }
versions=$("$readelf" -VW "$out")
newest=$(grep -o 'GLIBC_2\.[0-9]*' <<<"$versions" | sed 's/GLIBC_//' | sort -u -V | tail -n 1)
echo "cstt needs glibc $newest and $(grep -o 'GLIBCXX_3[0-9.]*' <<<"$versions" | sort -u -V | tail -n 1)" >&2
[ "$(printf '%s\n' "$newest" "$glibc_at_most" | sort -V | tail -n 1)" = "$glibc_at_most" ] || { echo "that is more than glibc $glibc_at_most" >&2; exit 1; }
if grep -a -q -F "${private[@]}" "$out"; then echo "a build path is left in cstt:" >&2; grep -a -o -F "${private[@]}" "$out" | sort | uniq -c >&2; exit 1; fi

# Started with the libraries it was built against: this machine need not have any. It names its version, and a model that is not
# there is refused with a line and exit code 2; nothing is fetched.
libraries=$(cat "$cc/nix-support/orig-libc")/lib:$cxx_library:$vulkan/lib
start=("$(cat "$cc/nix-support/orig-libc")/lib/ld-linux-x86-64.so.2" --library-path "$libraries" "$out")
said=$(env -i "${start[@]}" --version)
[ "$said" = "cstt $CIDR_RELEASE_VERSION" ] || { echo "cstt --version says $said, not $CIDR_RELEASE_VERSION" >&2; exit 1; }
code=0
said=$(env -i "${start[@]}" --model cohere-transcribe-2.0-q8 --models "$work/no-models" nothing.wav 2>&1) || code=$?
{ [ "$code" = 2 ] && [[ $said == *"fetch it first"* ]]; } || { echo "cstt without its model: exit $code, $said" >&2; exit 1; }
