# llvm-mingw (clang, lld, libc++ and the mingw-w64 UCRT runtime) for x86_64-pc-windows-gnullvm: the upstream release, pinned
# by its hash, only unpacked and patched for the Nix loader; nothing is compiled. The same release and the same treatment as
# the Windows build of the office repositories. The release script builds it from the pinned nixpkgs.
pkgs:
pkgs.stdenv.mkDerivation {
  pname = "llvm-mingw";
  version = "20261104";
  src = pkgs.fetchurl {
    url = "https://github.com/mstorsjo/llvm-mingw/releases/download/20261104/llvm-mingw-20261104-ucrt-ubuntu-22.04-x86_64.tar.xz";
    hash = "sha256-kZOAQD3ofco8WBwgUyMM0pivXokShmKLoGE7f+03CSY=";
  };
  nativeBuildInputs = [ pkgs.autoPatchelfHook ];
  buildInputs = [ pkgs.stdenv.cc.cc.lib pkgs.zlib pkgs.zstd ];
  dontConfigure = true;
  dontBuild = true;
  # The archive holds Windows objects and import libraries next to the Linux tools.
  dontStrip = true;
  installPhase = ''
    mkdir -p "$out"
    cp -r . "$out"/
    # The debugger is no part of a build and would pull libxml2, xz and ncurses in.
    rm -f "$out"/bin/lldb* "$out"/lib/liblldb*
    # Rust links `-lunwind`; with the import library there the program would need libunwind.dll, which Windows does not have.
    rm -f "$out"/*-w64-mingw32/lib/libunwind.dll.a "$out"/*-w64-mingw32/lib/libc++.dll.a
  '';
}
