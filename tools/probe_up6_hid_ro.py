"""Read-only probe for Shanling UP6 USB HID collections (COL01=41B, COL03=65B)."""

from __future__ import annotations

import ctypes
from ctypes import wintypes
import sys

from probe_devices import (
    DIGCF_DEVICEINTERFACE,
    DIGCF_PRESENT,
    FILE_SHARE_READ,
    FILE_SHARE_WRITE,
    GUID,
    HIDP_CAPS,
    INVALID_HANDLE_VALUE,
    OPEN_EXISTING,
    SP_DEVICE_INTERFACE_DATA,
    hid,
    kernel32,
    setupapi,
)

GENERIC_READ = 0x80000000
GENERIC_WRITE = 0x40000000
FILE_FLAG_OVERLAPPED = 0x40000000
ERROR_IO_PENDING = 997
WAIT_OBJECT_0 = 0
WAIT_TIMEOUT = 0x00000102


class OVERLAPPED(ctypes.Structure):
    _fields_ = [
        ("Internal", ctypes.c_void_p),
        ("InternalHigh", ctypes.c_void_p),
        ("Offset", wintypes.DWORD),
        ("OffsetHigh", wintypes.DWORD),
        ("hEvent", wintypes.HANDLE),
    ]


kernel32.CreateEventW.argtypes = [ctypes.c_void_p, wintypes.BOOL, wintypes.BOOL, wintypes.LPCWSTR]
kernel32.CreateEventW.restype = wintypes.HANDLE
kernel32.WriteFile.argtypes = [
    ctypes.c_void_p,
    ctypes.c_void_p,
    wintypes.DWORD,
    ctypes.POINTER(wintypes.DWORD),
    ctypes.POINTER(OVERLAPPED),
]
kernel32.WriteFile.restype = wintypes.BOOL
kernel32.ReadFile.argtypes = [
    ctypes.c_void_p,
    ctypes.c_void_p,
    wintypes.DWORD,
    ctypes.POINTER(wintypes.DWORD),
    ctypes.POINTER(OVERLAPPED),
]
kernel32.ReadFile.restype = wintypes.BOOL
kernel32.WaitForSingleObject.argtypes = [wintypes.HANDLE, wintypes.DWORD]
kernel32.WaitForSingleObject.restype = wintypes.DWORD
kernel32.GetOverlappedResult.argtypes = [
    ctypes.c_void_p,
    ctypes.POINTER(OVERLAPPED),
    ctypes.POINTER(wintypes.DWORD),
    wintypes.BOOL,
]
kernel32.GetOverlappedResult.restype = wintypes.BOOL
kernel32.CancelIo.argtypes = [ctypes.c_void_p]
kernel32.CancelIo.restype = wintypes.BOOL


def find_up6_hid_cols() -> list[tuple[str, int, int, int]]:
    hid_guid = GUID()
    hid.HidD_GetHidGuid(ctypes.byref(hid_guid))
    hdevinfo = setupapi.SetupDiGetClassDevsW(
        ctypes.byref(hid_guid), None, None, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE
    )
    out = []
    if hdevinfo == INVALID_HANDLE_VALUE or not hdevinfo:
        return out
    try:
        idx = 0
        while True:
            ifdata = SP_DEVICE_INTERFACE_DATA()
            ifdata.cbSize = ctypes.sizeof(SP_DEVICE_INTERFACE_DATA)
            if not setupapi.SetupDiEnumDeviceInterfaces(
                hdevinfo, None, ctypes.byref(hid_guid), idx, ctypes.byref(ifdata)
            ):
                break
            idx += 1
            needed = wintypes.DWORD(0)
            setupapi.SetupDiGetDeviceInterfaceDetailW(
                hdevinfo, ctypes.byref(ifdata), None, 0, ctypes.byref(needed), None
            )
            if not needed.value:
                continue
            buf = ctypes.create_string_buffer(needed.value)
            cb_size = 8 if ctypes.sizeof(ctypes.c_void_p) == 8 else 6
            ctypes.memmove(buf, ctypes.byref(wintypes.DWORD(cb_size)), 4)
            if not setupapi.SetupDiGetDeviceInterfaceDetailW(
                hdevinfo, ctypes.byref(ifdata), buf, needed.value, ctypes.byref(needed), None
            ):
                continue
            path = buf.raw[4:].decode("utf-16-le", errors="ignore").split("\x00", 1)[0]
            if "vid_20b1&pid_301f" not in path.lower():
                continue
            h = kernel32.CreateFileW(path, 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, 0, None)
            if not h or h == INVALID_HANDLE_VALUE:
                print(f"Cannot query {path}: err={ctypes.get_last_error()}")
                continue
            try:
                preparsed = ctypes.c_void_p()
                if hid.HidD_GetPreparsedData(h, ctypes.byref(preparsed)):
                    try:
                        caps = HIDP_CAPS()
                        if hid.HidP_GetCaps(preparsed, ctypes.byref(caps)) == 0x00110000:
                            if caps.OutputReportByteLength > 0:
                                rid = 1 if caps.OutputReportByteLength == 41 else (3 if caps.OutputReportByteLength == 65 else 0)
                                out.append((path, rid, caps.InputReportByteLength, caps.OutputReportByteLength))
                    finally:
                        hid.HidD_FreePreparsedData(preparsed)
            finally:
                kernel32.CloseHandle(h)
    finally:
        setupapi.SetupDiDestroyDeviceInfoList(hdevinfo)
    return out


def xfer_hid(path: str, report_id: int, in_len: int, out_len: int, label: str, payload: bytes) -> None:
    h = kernel32.CreateFileW(
        path,
        GENERIC_READ | GENERIC_WRITE,
        FILE_SHARE_READ | FILE_SHARE_WRITE,
        None,
        OPEN_EXISTING,
        FILE_FLAG_OVERLAPPED,
        None,
    )
    if not h or h == INVALID_HANDLE_VALUE:
        print(f"  [{label}] Open RW failed: winerror={ctypes.get_last_error()}")
        return
    ev_r = kernel32.CreateEventW(None, True, False, None)
    ev_w = kernel32.CreateEventW(None, True, False, None)
    try:
        # Arm async read first so we don't miss fast replies
        rbuf = ctypes.create_string_buffer(in_len)
        ov_r = OVERLAPPED(hEvent=ev_r)
        nread = wintypes.DWORD(0)
        ok_r = kernel32.ReadFile(h, rbuf, in_len, ctypes.byref(nread), ctypes.byref(ov_r))
        err_r = 0 if ok_r else ctypes.get_last_error()

        # Prepare padded output report
        wdata = bytes([report_id]) + payload
        if len(wdata) < out_len:
            wdata += b"\x00" * (out_len - len(wdata))
        wbuf = ctypes.create_string_buffer(wdata[:out_len], out_len)
        ov_w = OVERLAPPED(hEvent=ev_w)
        nwritten = wintypes.DWORD(0)
        ok_w = kernel32.WriteFile(h, wbuf, out_len, ctypes.byref(nwritten), ctypes.byref(ov_w))
        if not ok_w:
            err_w = ctypes.get_last_error()
            if err_w == ERROR_IO_PENDING:
                wr = kernel32.WaitForSingleObject(ev_w, 500)
                if wr == WAIT_OBJECT_0:
                    kernel32.GetOverlappedResult(h, ctypes.byref(ov_w), ctypes.byref(nwritten), False)
                else:
                    kernel32.CancelIo(h)
                    print(f"  [{label}] WriteFile timed out")
                    return
            else:
                kernel32.CancelIo(h)
                print(f"  [{label}] WriteFile failed: winerror={err_w}")
                return

        # Wait up to 400ms for reply
        if ok_r:
            got = rbuf.raw[: nread.value]
            print(f"  [{label}] Wrote {nwritten.value}B -> IMMEDIATE REPLY ({len(got)}B): {got.hex(' ')}")
        elif err_r == ERROR_IO_PENDING:
            rr = kernel32.WaitForSingleObject(ev_r, 400)
            if rr == WAIT_OBJECT_0:
                kernel32.GetOverlappedResult(h, ctypes.byref(ov_r), ctypes.byref(nread), False)
                got = rbuf.raw[: nread.value]
                print(f"  [{label}] Wrote {nwritten.value}B -> REPLY ({len(got)}B): {got.hex(' ')}")
            else:
                kernel32.CancelIo(h)
                print(f"  [{label}] Wrote {nwritten.value}B -> no reply (timeout)")
        else:
            print(f"  [{label}] ReadFile failed: winerror={err_r}")
    finally:
        kernel32.CloseHandle(ev_r)
        kernel32.CloseHandle(ev_w)
        kernel32.CloseHandle(h)


def main() -> None:
    cols = find_up6_hid_cols()
    if not cols:
        print("No bidirectional HID collections found for UP6 (VID_20B1&PID_301F).")
        return

    # Strictly read-only query commands
    queries = [
        ("H7_API_VERSION", bytes.fromhex("C7 A3 05 00 00 00 00 00")),
        ("H7_BATTERY", bytes.fromhex("C7 A3 0C 00 00 00 00 00")),
        ("H7_READPARAM", bytes.fromhex("C7 A3 F0 00 00 00 00 00")),
        ("GAIA_BREDR_GET_BATT", bytes.fromhex("FF 01 00 00 00 0A 03 02")),
        ("GAIA_BREDR_GET_VER", bytes.fromhex("FF 01 00 00 00 0A 03 00")),
        ("GAIA_BLE_GET_BATT", bytes.fromhex("00 0A 03 02")),
    ]

    for path, rid, in_len, out_len in cols:
        print(f"\n=== Testing ReportID=0x{rid:02X} (In={in_len}, Out={out_len}) ===")
        print(f"Path: {path}")
        for label, payload in queries:
            xfer_hid(path, rid, in_len, out_len, label, payload)


if __name__ == "__main__":
    main()
