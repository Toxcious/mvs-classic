"""Find UE 4.26 reflected property offsets (FPropertyParamsBaseWithOffset) in a shipping exe.

Usage: python ue_prop_offsets.py <exe> <name> [<name> ...]
For each name, finds the ASCII string, every 8-byte pointer to it in the image, and prints the
params struct fields at that pointer: flags (u64 @+16), gen flags (u8 @+24), array dim (@+32), offset (@+36).
"""
import struct, sys

def sections(b):
    pe = struct.unpack_from('<I', b, 0x3c)[0]
    n = struct.unpack_from('<H', b, pe + 6)[0]
    opt = struct.unpack_from('<H', b, pe + 20)[0]
    base = struct.unpack_from('<Q', b, pe + 24 + 24)[0]
    out = []
    o = pe + 24 + opt
    for i in range(n):
        name = b[o:o + 8].rstrip(b'\0').decode()
        vsz, va, rsz, raw = struct.unpack_from('<IIII', b, o + 8)
        out.append((name, va, vsz, raw, rsz))
        o += 40
    return base, out

def main():
    b = open(sys.argv[1], 'rb').read()
    base, secs = sections(b)
    def off2va(off):
        for _, va, vsz, raw, rsz in secs:
            if raw <= off < raw + rsz: return base + va + off - raw
    def va2off(v):
        for _, va, vsz, raw, rsz in secs:
            if base + va <= v < base + va + rsz: return raw + v - base - va
    for name in sys.argv[2:]:
        pat = name.encode() + b'\0'
        i = 0
        while True:
            i = b.find(pat, i)
            if i < 0: break
            if i == 0 or b[i - 1] == 0:
                sva = off2va(i)
                ptr = struct.pack('<Q', sva)
                j = 0
                while True:
                    j = b.find(ptr, j)
                    if j < 0: break
                    if j % 8 == 0:
                        flags, = struct.unpack_from('<Q', b, j + 16)
                        gen = b[j + 24]
                        dim, offs = struct.unpack_from('<ii', b, j + 32)
                        print(f'{name}: str {sva:#x} params {off2va(j):#x} gen {gen:#x} flags {flags:#x} dim {dim} offset {offs:#x}')
                    j += 8
            i += 1

main()

def dump_range(path, lo, hi):
    """Print every params struct in [lo, hi) whose name pointer is a C string (walks 8-byte steps)."""
    b = open(path, 'rb').read()
    base, secs = sections(b)
    def va2off(v):
        for _, va, vsz, raw, rsz in secs:
            if base + va <= v < base + va + rsz: return raw + v - base - va
    v = lo
    while v < hi:
        o = va2off(v)
        p, = struct.unpack_from('<Q', b, o)
        so = va2off(p) if base <= p < base + 0x10000000 else None
        if so is not None:
            e = b.find(b'\0', so)
            s = b[so:e]
            if 2 < len(s) < 80 and all(32 < c < 127 for c in s):
                gen = b[o + 24]
                dim, offs = struct.unpack_from('<ii', b, o + 32)
                if dim == 1 and 0 <= offs < 0x10000:
                    print(f'{v:#x} {s.decode():40s} gen {gen:#04x} offset {offs:#x}')
        v += 8
