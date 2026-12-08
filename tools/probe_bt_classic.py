"""Zero-dependency Windows Bluetooth Classic (BR/EDR) & RFCOMM probe for Shanling UP6."""

from __future__ import annotations

import ctypes
from ctypes import wintypes
import socket
import sys


class SYSTEMTIME(ctypes.Structure):
    _fields_ = [
        ("wYear", wintypes.WORD),
        ("wMonth", wintypes.WORD),
        ("wDayOfWeek", wintypes.WORD),
        ("wDay", wintypes.WORD),
        ("wHour", wintypes.WORD),
        ("wMinute", wintypes.WORD),
        ("wSecond", wintypes.WORD),
        ("wMilliseconds", wintypes.WORD),
    ]


class BLUETOOTH_DEVICE_SEARCH_PARAMS(ctypes.Structure):
    _fields_ = [
        ("dwSize", wintypes.DWORD),
        ("fReturnAuthenticated", wintypes.BOOL),
        ("fReturnRemembered", wintypes.BOOL),
        ("fReturnUnknown", wintypes.BOOL),
        ("fReturnConnected", wintypes.BOOL),
        ("fIssueInquiry", wintypes.BOOL),
        ("cTimeoutMultiplier", ctypes.c_ubyte),
        ("hRadio", wintypes.HANDLE),
    ]


class BLUETOOTH_DEVICE_INFO(ctypes.Structure):
    _fields_ = [
        ("dwSize", wintypes.DWORD),
        ("Address", ctypes.c_uint64),
        ("ulClassofDevice", wintypes.ULONG),
        ("fConnected", wintypes.BOOL),
        ("fRemembered", wintypes.BOOL),
        ("fAuthenticated", wintypes.BOOL),
        ("stLastSeen", SYSTEMTIME),
        ("stLastUsed", SYSTEMTIME),
        ("szName", wintypes.WCHAR * 248),
    ]


bth = ctypes.WinDLL("BluetoothApis.dll", use_last_error=True)
bth.BluetoothFindFirstDevice.argtypes = [
    ctypes.POINTER(BLUETOOTH_DEVICE_SEARCH_PARAMS),
    ctypes.POINTER(BLUETOOTH_DEVICE_INFO),
]
bth.BluetoothFindFirstDevice.restype = wintypes.HANDLE
bth.BluetoothFindNextDevice.argtypes = [wintypes.HANDLE, ctypes.POINTER(BLUETOOTH_DEVICE_INFO)]
bth.BluetoothFindNextDevice.restype = wintypes.BOOL
bth.BluetoothFindDeviceClose.argtypes = [wintypes.HANDLE]
bth.BluetoothFindDeviceClose.restype = wintypes.BOOL


def fmt_mac(addr: int) -> str:
    b = addr.to_bytes(6, "big")
    return ":".join(f"{x:02X}" for x in b)


def list_bt_devices(inquiry: bool = False) -> list[dict[str, object]]:
    params = BLUETOOTH_DEVICE_SEARCH_PARAMS()
    params.dwSize = ctypes.sizeof(BLUETOOTH_DEVICE_SEARCH_PARAMS)
    params.fReturnAuthenticated = True
    params.fReturnRemembered = True
    params.fReturnUnknown = inquiry
    params.fReturnConnected = True
    params.fIssueInquiry = inquiry
    params.cTimeoutMultiplier = 4 if inquiry else 0
    params.hRadio = None

    info = BLUETOOTH_DEVICE_INFO()
    info.dwSize = ctypes.sizeof(BLUETOOTH_DEVICE_INFO)

    h = bth.BluetoothFindFirstDevice(ctypes.byref(params), ctypes.byref(info))
    if not h:
        err = ctypes.get_last_error()
        if err != 259:  # ERROR_NO_MORE_ITEMS
            print(f"BluetoothFindFirstDevice error={err}")
        return []

    out = []
    try:
        while True:
            out.append(
                {
                    "name": info.szName,
                    "mac": fmt_mac(info.Address),
                    "connected": bool(info.fConnected),
                    "paired": bool(info.fAuthenticated),
                    "remembered": bool(info.fRemembered),
                    "cod": f"0x{info.ulClassofDevice:06X}",
                }
            )
            info = BLUETOOTH_DEVICE_INFO()
            info.dwSize = ctypes.sizeof(BLUETOOTH_DEVICE_INFO)
            if not bth.BluetoothFindNextDevice(h, ctypes.byref(info)):
                break
    finally:
        bth.BluetoothFindDeviceClose(h)
    return out


def main() -> None:
    print(f"Python AF_BLUETOOTH supported: {hasattr(socket, 'AF_BLUETOOTH')}")
    inquiry = "--scan" in sys.argv
    print(f"Listing Windows Bluetooth devices (active inquiry={inquiry})...")
    devs = list_bt_devices(inquiry=inquiry)
    print(f"Found {len(devs)} device(s):")
    for d in devs:
        print(
            f"  - {d['name']!r:30s} MAC={d['mac']} "
            f"connected={d['connected']} paired={d['paired']} remembered={d['remembered']} cod={d['cod']}"
        )


if __name__ == "__main__":
    main()
