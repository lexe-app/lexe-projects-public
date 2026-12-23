"""Predict boot measurements for a UKI on an Azure confidential VM.

Usage: lexe-cloud-measure <uki.efi>

Prints the UKI's SHA-256 and Authenticode hashes and the vTPM values for
PCRs 4, 9 and 11 in the SHA-256 bank as JSON. The predictions assume the
VM boots the UKI from the ESP's removable-media path, without a boot
loader or shim and with Secure Boot off. They reflect the values after
systemd's `ready` boot phase.

- PCR 4: the firmware's "Calling EFI Application from Boot Option" action
  and separator, then the UKI's Authenticode hash.
- PCR 9: the kernel EFI stub's LoadOptions (the command line as UTF-16LE
  with a NUL) and the initrd systemd-stub hands it: `.initrd`, then a cpio
  carrying `.osrel` as /.extra/os-release.
- PCR 11: systemd-stub's name and contents of each UKI section, then
  systemd-pcrphase's boot phases.

The predictions follow systemd-stub 262 (src/boot/stub.c, cpio.c) and
Linux's EFI stub. The ESP prevents the stub from adding a boot secret
(`image.nix`). The script rejects UKI sections that would change the
measurements.
"""

import hashlib
import json
import struct
import sys

# Supported sections in the order systemd-stub measures them into PCR 11
# (src/fundamental/uki.c).
MEASURED_SECTIONS = [".linux", ".osrel", ".cmdline", ".initrd", ".uname",
                     ".sbat"]
# Sections that add initrds, PCR 11 events or boot profiles.
UNSUPPORTED_SECTIONS = [".ucode", ".splash", ".dtb", ".pcrsig", ".pcrpkey",
                        ".profile", ".dtbauto", ".hwids", ".efifw"]
PHASES = ["enter-initrd", "leave-initrd", "sysinit", "ready"]

# The end of a cpio archive as systemd-stub writes it (pack_cpio_trailer).
CPIO_TRAILER = (b"070701" + b"00000000" * 4 + b"00000001"
                + b"00000000" * 6 + b"0000000B" + b"00000000"
                + b"TRAILER!!!\0\0\0\0")


def sha256(data):
    return hashlib.sha256(data).digest()


def extend(digests):
    pcr = bytes(32)
    for digest in digests:
        pcr = sha256(pcr + digest)
    return pcr


def pe_layout(uki):
    """Offsets of the PE32+ fields Authenticode skips, and the sections."""
    pe = struct.unpack_from("<I", uki, 0x3C)[0]
    if uki[pe:pe + 4] != b"PE\0\0":
        sys.exit("not a PE image")
    n_sections, = struct.unpack_from("<H", uki, pe + 6)
    optional_size, = struct.unpack_from("<H", uki, pe + 20)
    optional = pe + 24
    if struct.unpack_from("<H", uki, optional)[0] != 0x20B:
        sys.exit("not a PE32+ image")
    checksum = optional + 64
    headers_size, = struct.unpack_from("<I", uki, optional + 60)
    # The certificate table is data directory entry 4.
    cert_entry = optional + 112 + 4 * 8
    _, cert_size = struct.unpack_from("<II", uki, cert_entry)

    sections = {}
    for i in range(n_sections):
        header = optional + optional_size + 40 * i
        name = uki[header:header + 8].rstrip(b"\0").decode()
        vsize, _, rsize, rptr = struct.unpack_from("<IIII", uki, header + 8)
        if name in sections:
            sys.exit(f"duplicate section {name}")
        sections[name] = (vsize, rsize, rptr)
    return checksum, cert_entry, headers_size, cert_size, sections


def authenticode(uki):
    """PE Authenticode SHA-256: the headers without the checksum and the
    certificate table entry, the sections in file order, then any data
    before the certificate table."""
    checksum, cert_entry, headers_size, cert_size, sections = pe_layout(uki)
    h = hashlib.sha256()
    h.update(uki[:checksum])
    h.update(uki[checksum + 4:cert_entry])
    h.update(uki[cert_entry + 8:headers_size])
    hashed = headers_size
    for _, rsize, rptr in sorted(sections.values(), key=lambda s: s[2]):
        h.update(uki[rptr:rptr + rsize])
        hashed += rsize
    if len(uki) > hashed + cert_size:
        h.update(uki[hashed:len(uki) - cert_size])
    return h.digest()


def loaded_sections(uki):
    """Return each section as systemd-stub loads it in memory for measurement
    and use at boot. Truncate or zero-pad the raw data to the virtual size."""
    out = {}
    for name, (vsize, rsize, rptr) in pe_layout(uki)[4].items():
        data = uki[rptr:rptr + min(vsize, rsize)]
        out[name] = data + bytes(vsize - len(data))
    return out


def pad4(data):
    return data + bytes(-len(data) % 4)


def cpio_entry(inode, mode, name, contents=b""):
    """One newc cpio entry, as systemd-stub's pack_cpio_one/_dir write it."""
    fields = [inode, mode, 0, 0, 1, 0, len(contents), 0, 0, 0, 0,
              len(name) + 1, 0]
    header = b"070701" + b"".join(b"%08x" % f for f in fields)
    return pad4(header + name + b"\0") + pad4(contents)


def osrel_cpio(osrel):
    """Build the cpio archive systemd-stub makes for `.osrel`."""
    return (cpio_entry(1, 0o040555, b".extra")
            + cpio_entry(2, 0o100444, b".extra/os-release", osrel)
            + CPIO_TRAILER)


def stub_cmdline(section):
    """Clean the command line as systemd-stub does in mangle_stub_cmdline.
    Replace control characters with spaces, then trim spaces at both ends."""
    text = section.split(b"\0", 1)[0].decode()
    text = "".join(" " if ord(c) <= 0x20 or ord(c) == 0x7F else c
                   for c in text)
    return text.strip(" ")


def predict(uki):
    sections = loaded_sections(uki)
    unsupported = [s for s in UNSUPPORTED_SECTIONS if s in sections]
    if unsupported:
        sys.exit(f"unsupported UKI sections: {', '.join(unsupported)}")

    pcr4 = [
        sha256(b"Calling EFI Application from Boot Option"),
        sha256(bytes(4)),
        authenticode(uki),
    ]

    cmdline = stub_cmdline(sections[".cmdline"])
    initrd = pad4(sections[".initrd"]) + osrel_cpio(sections[".osrel"])
    pcr9 = [sha256((cmdline + "\0").encode("utf-16-le")), sha256(initrd)]

    pcr11 = [
        digest
        for name in MEASURED_SECTIONS
        if name in sections
        for digest in (sha256(name.encode() + b"\0"), sha256(sections[name]))
    ]
    pcr11 += [sha256(phase.encode()) for phase in PHASES]

    return {
        "uki-sha256": sha256(uki).hex(),
        "uki-authenticode-sha256": authenticode(uki).hex(),
        "azure-cvm": {
            "pcr4": extend(pcr4).hex(),
            "pcr9": extend(pcr9).hex(),
            "pcr11": extend(pcr11).hex(),
        },
    }


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__.splitlines()[2])
    with open(sys.argv[1], "rb") as f:
        uki = f.read()
    json.dump(predict(uki), sys.stdout, indent=2)
    print()


if __name__ == "__main__":
    main()
