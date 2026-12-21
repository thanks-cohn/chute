# Linux ABI and distribution scope

Both binaries target baseline x86-64 and require a Linux kernel with IPv4
loopback sockets, readable same-network-namespace TCP metadata under `/proc`,
a boot ID and uptime information, random source, local filesystem locks,
atomic same-filesystem rename and durable file/directory sync. Rootless
execution is required. An installed systemd service uses a user manager.
The manual Worker needs no service manager. The scripts use Bash, GNU
coreutils, `readlink`, `realpath`, `sha256sum` and util-linux `flock`.
SQLite is linked into the Worker. Neither executable relies on a system Python,
browser plug-in SDK or package manager.

| Build | Worker ABI | Harness ABI |
| --- | --- | --- |
| Preserved GNU release at `6bb2e81a0082bfdb5de2eab8bafb687af2508e0b` | GNU ELF interpreter `/lib64/ld-linux-x86-64.so.2`; glibc 2.34; `libgcc_s.so.1`. Size 6,285,752 bytes | Same GNU interpreter and libraries; glibc 2.39. Size 3,438,440 bytes |
| musl release at `e24dd3a3c6234d94252b3fe3fa330d42a1fd543a` | Static x86-64 Linux PIE, with the Linux kernel as its runtime ABI. Size 6,382,576 bytes | Same static x86-64 Linux PIE and OS requirements. Size 3,528,800 bytes |

The GNU executables declare `libc.so.6`, `libm.so.6`, `libgcc_s.so.1`
and `ld-linux-x86-64.so.2` in DT_NEEDED. The harness's process code also
references `pidfd_getpid` and `pidfd_spawnp` at GLIBC_2.39. BUILDINFO lists
the measured sizes, compiler, CPU target, and ELF requirements for the
specific archive. No separate libc package is required at runtime for the
static executables. Static linking cannot establish a minimum tested kernel
beyond actual execution. Debian 13 Linux 6.18.64 x86-64 is the available
test host. Garuda and representative Debian/Ubuntu, Fedora and other
distributions require their own installation and Store UI verification.
Restricted `/proc`, non-Linux hosts or other architectures are outside the
supported candidate configuration. Sandboxed browser packages can have
their own network policies.

## Build the optional static package

Install Rust's pinned `x86_64-unknown-linux-musl` standard library. Use a
musl-targeting C compiler for the bundled SQLite compilation. The candidate
used Debian Trixie musl headers and GCC 14.2.0. Refer to the package's
MUSL-BUILD-MANIFEST for source-package hashes and toolchain preparation.
The base link uses Rust's self-contained musl objects.

```sh
rustup target add x86_64-unknown-linux-musl
CHUTE_PACKAGE_TARGET=x86_64-unknown-linux-musl \
CC_x86_64_unknown_linux_musl=musl-gcc \
CHUTE_MUSL_COPYRIGHT=/usr/share/doc/musl/copyright \
linux-worker/package/package.sh
```

Default GNU output remains under `dist/linux-beta`. Static output goes under
`dist/linux-beta/musl`. The packaging script rejects a dynamic interpreter
or DT_NEEDED entry for either executable when the static target is selected.
See the artifacts' separate SHA-256 manifests and qualification reports.

The static ELF files had no PT_INTERP or DT_NEEDED entries. Both retained PIE,
a non-executable stack and a GNU_RELRO segment. Static dependencies are updated
with a new package build. The GNU archive is preserved independently, SHA-256
`470e369f4ee89dccdfdc25320359d4a0cef90184d37faa9bef882e7a281aa5ab`.
The static archive SHA-256 is
`11297604611aeba357a32dd80aa4b6ef96dc713e3f0deac4e2973988e6a3f026`.
Each archive includes BUILDINFO and inner checksums.

Both extracted packages passed the August golden comparison, legacy
import/export, a 1,000-cycle load and a four-client streamed checksum test.
A GNU → musl → GNU process sequence kept the original, active membership and
reliability history. The paired local performance results are in
[PERFORMANCE.md](PERFORMANCE.md).

The static archive matched byte-for-byte after a clean Cargo build in an
independent target directory using the same source commit and toolchain.
