# cstt-gguf

Whole recordings to text: a talk, an interview, a meeting, hours of it, with the
time of every word. A back end of [`cstt`](../../docs/cstt/README.md), run by
[transcribe.cpp](https://github.com/handy-computer/transcribe.cpp), and the
program `cstt`. For spoken commands and short utterances take `cstt-local`,
whose models are a fortieth of the size.

Nothing that is said leaves the machine. The only network use is fetching the
model, once, when you ask for it.

## The program `cstt`

```sh
cstt --list                                          # the models it knows
cstt --model cohere-transcribe-2.0-q8 --fetch --language de talk.mp3 > talk.txt
cstt --model cohere-transcribe-2.0-q8 --language de --to vtt film.mp4 > film.vtt
```

| Option | |
|---|---|
| `--model ID` | needed; one of `--list` |
| `--models DIR` | where the models lie, each in `DIR/ID/`; default `CSTT_CACHE`, else `$XDG_CACHE_HOME/cstt`, else `~/.cache/cstt` |
| `--fetch` | fetch the model first if it is not there (2.4 GB), from its pinned revision; it is checked against its SHA-256 |
| `--language TAG` | what is spoken, such as `de` or `de-CH`. Tell it: without, the model guesses and does not say what it took the language for |
| `--to text`, `vtt` or `json` | below; `text` without it |
| `--device` | `auto` (the graphics card, else the processor), `gpu`, `cpu`, `vulkan` |
| `--threads N` | of the processor; without it at most 8, and more are seldom faster: they wait for each other |
| `--licences` | those of what is compiled in |

The recording is any file with sound that `ffmpeg` reads, films too; `ffmpeg`
has to be installed. The answer goes to standard output, everything else to
standard error; what there is to say about a transcript that did come starts
with `note: `.

- **`text`**: a new paragraph where the speaker ends a sentence and pauses for
  at least a second and a half.
- **`vtt`**: subtitles as WebVTT, at most two lines of 42 characters and seven
  seconds each, cut where the speaker cuts.
- **`json`**: one object with `schema` (1), `model`, `revision`, `device`,
  `language` (as it was told), `duration_ms`, `incomplete`, `text` and `words`,
  each `{"text", "start_ms", "end_ms"}`.

`incomplete` is true, and a `note: ` on standard error says so, when the model got
lost in a part of the recording, which music or noise can do to it. The rest is
there and right; around that place words may be missing or wrong.

Exit code 0: there is a transcript. 2: there is none, and standard error says
why.

**A card that is busy.** With less free memory than the model needs (2.9 GB),
the card is left alone and the processor does the work. A driver would take the
memory all the same and push out what other programs have there.

## Models

| ID | What | Languages | Licence |
|---|---|---|---|
| `cohere-transcribe-2.0-q8` | CohereLabs' Transcribe 2.0, int8, 2.4 GB | 14, among them German, English, French, Italian | Apache-2.0 |

Tried on 2026-12-31 with a spoken Wikipedia article (German, 13:16 minutes,
one reader, a good microphone) on a Radeon RX 6800: 14 seconds, 2.5 GB of the
card's memory. Of 1,192 words about ten were wrong, most of them names. On the
processor (8 threads, a busy machine) a minute of it took 26 seconds. Not
tried: several people who talk at once, dialect, a bad line, other languages
than German.

It does not know who speaks.

## Build

```sh
cargo build --release -p cstt-gguf --features download            # processor only
cargo build --release -p cstt-gguf --features download,vulkan     # and graphics cards
```

It compiles transcribe.cpp from source: cmake and a C++ compiler. `vulkan` also
needs `glslc` and the headers of Vulkan and SPIR-V, and the program then needs
`libvulkan.so.1` to start, with or without a card. `TRANSCRIBE_CMAKE_ARGS` hands
options to cmake; without any the engine is compiled for the processor of the
building machine and may not run on another.

**Released:** `cstt-v<version>-x86_64-unknown-linux-gnu` (tag `cstt-v<version>`),
with `vulkan`, for a processor of level x86-64-v3 (Intel from Haswell, AMD from
Excavator; an older one is refused with a line). It needs glibc and
`libvulkan.so.1`; [docs/BUILDS.md](../../docs/BUILDS.md) says which.

Do not link this package and `cggf` with `llama` into one program: both bring a
ggml of their own.
