#!/usr/bin/env python3
"""make_res.py OUT.res FILENAME DESCRIPTION [--app]

Writes the version details that Windows shows under Properties -> Details, and for programs a
manifest that says no administrator rights are needed. lld-link takes the result as it is."""
import struct
import sys

VERSION = (3, 4, 1, 0)
STRINGS = {
    "CompanyName": "YesterMester",
    "ProductName": "YestersOptimizedPrisonArchitect",
    "ProductVersion": "3.4.1",
    "FileVersion": "3.4.1",
    "LegalCopyright": "MIT License - github.com/YesterMester/YestersOptimizedPrisonArchitect",
}
MANIFEST = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges>
    <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
  </requestedPrivileges></security></trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1"><application>
    <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
    <supportedOS Id="{1f676c76-80e1-4239-95bb-83d0f6d0da78}"/>
    <supportedOS Id="{35138b9a-5d96-4fbd-8e2d-a2440225f93a}"/>
  </application></compatibility>
</assembly>
"""


def pad(data):
    return data + b"\0" * (-len(data) % 4)


def block(key, value=b"", children=b"", text=False):
    head = pad(b"\0" * 6 + (key + "\0").encode("utf-16le"))
    body = pad(head + value) + children if children else head + value
    length = len(value) // 2 if text else len(value)
    return struct.pack("<HHH", len(body), length, int(text)) + body[6:]


def version_info(filename, description, app):
    strings = {**STRINGS, "FileDescription": description, "OriginalFilename": filename, "InternalName": filename}
    table = b"".join(pad(block(k, (v + "\0").encode("utf-16le"), text=True)) for k, v in strings.items())
    high, low = VERSION[0] << 16 | VERSION[1], VERSION[2] << 16 | VERSION[3]
    fixed = struct.pack("<13I", 0xFEEF04BD, 0x10000, high, low, high, low, 0x3F, 0, 0x40004, 1 if app else 2, 0, 0, 0)
    names = pad(block("StringFileInfo", children=block("040904B0", children=table, text=True), text=True))
    language = block("VarFileInfo", children=block("Translation", struct.pack("<HH", 0x409, 0x4B0)), text=True)
    return block("VS_VERSION_INFO", fixed, names + language)


def resource(kind, name, data):
    header = struct.pack("<HHHH", 0xFFFF, kind, 0xFFFF, name) + struct.pack("<IHHII", 0, 0x1030, 0x409, 0, 0)
    return struct.pack("<II", len(data), len(header) + 8) + header + pad(data)


out, filename, description = sys.argv[1:4]
app = "--app" in sys.argv
res = struct.pack("<IIHHHH", 0, 32, 0xFFFF, 0, 0xFFFF, 0) + b"\0" * 16
res += resource(16, 1, version_info(filename, description, app))
if app:
    res += resource(24, 1, MANIFEST.encode())
open(out, "wb").write(res)
