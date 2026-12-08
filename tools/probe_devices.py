"""Zero-dependency Windows USB, HID, and Bluetooth/BLE device enumerator for Shanling UP6 discovery."""

from __future__ import annotations

import ctypes
from ctypes import wintypes
import re
import sys


# ---- Win32 constants ----
DIGCF_PRESENT = 0x00000002
DIGCF_ALLCLASSES = 0x00000004
DIGCF_DEVICEINTERFACE = 0x00000010

SPDRP_DEVICEDESC = 0x00000000
SPDRP_HARDWAREID = 0x00000001
SPDRP_COMPATIBLEIDS = 0x00000002
SPDRP_SERVICE = 0x00000004
SPDRP_CLASS = 0x00000007
SPDRP_MFG = 0x0000000B
SPDRP_FRIENDLYNAME = 0x0000000C
SPDRP_LOCATION_INFORMATION = 0x0000000D

INVALID_HANDLE_VALUE = ctypes.c_void_p(-1).value
FILE_SHARE_READ = 0x00000001
FILE_SHARE_WRITE = 0x00000002
OPEN_EXISTING = 3


class GUID(ctypes.Structure):
    _fields_ = [
        ("Data1", wintypes.DWORD),
        ("Data2", wintypes.WORD),
        ("Data3", wintypes.WORD),
        ("Data4", ctypes.c_ubyte * 8),
    ]


class SP_DEVINFO_DATA(ctypes.Structure):
    _fields_ = [
        ("cbSize", wintypes.DWORD),
        ("ClassGuid", GUID),
        ("DevInst", wintypes.DWORD),
        ("Reserved", ctypes.c_void_p),
    ]


class SP_DEVICE_INTERFACE_DATA(ctypes.Structure):
    _fields_ = [
        ("cbSize", wintypes.DWORD),
        ("InterfaceClassGuid", GUID),
        ("Flags", wintypes.DWORD),
        ("Reserved", ctypes.c_void_p),
    ]


class HIDD_ATTRIBUTES(ctypes.Structure):
    _fields_ = [
        ("Size", wintypes.ULONG),
        ("VendorID", wintypes.USHORT),
        ("ProductID", wintypes.USHORT),
        ("VersionNumber", wintypes.USHORT),
    ]


class HIDP_CAPS(ctypes.Structure):
    _fields_ = [
        ("Usage", wintypes.USHORT),
        ("UsagePage", wintypes.USHORT),
        ("InputReportByteLength", wintypes.USHORT),
        ("OutputReportByteLength", wintypes.USHORT),
        ("FeatureReportByteLength", wintypes.USHORT),
        ("Reserved", wintypes.USHORT * 17),
        ("NumberLinkCollectionNodes", wintypes.USHORT),
        ("NumberInputButtonCaps", wintypes.USHORT),
        ("NumberInputValueCaps", wintypes.USHORT),
        ("NumberInputDataIndices", wintypes.USHORT),
        ("NumberOutputButtonCaps", wintypes.USHORT),
        ("NumberOutputValueCaps", wintypes.USHORT),
        ("NumberOutputDataIndices", wintypes.USHORT),
        ("NumberFeatureButtonCaps", wintypes.USHORT),
        ("NumberFeatureValueCaps", wintypes.USHORT),
        ("NumberFeatureDataIndices", wintypes.USHORT),
    ]


setupapi = ctypes.WinDLL("setupapi", use_last_error=True)
hid = ctypes.WinDLL("hid", use_last_error=True)
kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)

# SetupAPI signatures
setupapi.SetupDiGetClassDevsW.argtypes = [
    ctypes.POINTER(GUID),
    wintypes.LPCWSTR,
    wintypes.HWND,
    wintypes.DWORD,
]
setupapi.SetupDiGetClassDevsW.restype = ctypes.c_void_p

setupapi.SetupDiEnumDeviceInfo.argtypes = [
    ctypes.c_void_p,
    wintypes.DWORD,
    ctypes.POINTER(SP_DEVINFO_DATA),
]
setupapi.SetupDiEnumDeviceInfo.restype = wintypes.BOOL

setupapi.SetupDiGetDeviceInstanceIdW.argtypes = [
    ctypes.c_void_p,
    ctypes.POINTER(SP_DEVINFO_DATA),
    wintypes.LPWSTR,
    wintypes.DWORD,
    ctypes.POINTER(wintypes.DWORD),
]
setupapi.SetupDiGetDeviceInstanceIdW.restype = wintypes.BOOL

setupapi.SetupDiGetDeviceRegistryPropertyW.argtypes = [
    ctypes.c_void_p,
    ctypes.POINTER(SP_DEVINFO_DATA),
    wintypes.DWORD,
    ctypes.POINTER(wintypes.DWORD),
    ctypes.c_void_p,
    wintypes.DWORD,
    ctypes.POINTER(wintypes.DWORD),
]
setupapi.SetupDiGetDeviceRegistryPropertyW.restype = wintypes.BOOL

setupapi.SetupDiEnumDeviceInterfaces.argtypes = [
    ctypes.c_void_p,
    ctypes.POINTER(SP_DEVINFO_DATA),
    ctypes.POINTER(GUID),
    wintypes.DWORD,
    ctypes.POINTER(SP_DEVICE_INTERFACE_DATA),
]
setupapi.SetupDiEnumDeviceInterfaces.restype = wintypes.BOOL

setupapi.SetupDiGetDeviceInterfaceDetailW.argtypes = [
    ctypes.c_void_p,
    ctypes.POINTER(SP_DEVICE_INTERFACE_DATA),
    ctypes.c_void_p,
    wintypes.DWORD,
    ctypes.POINTER(wintypes.DWORD),
    ctypes.POINTER(SP_DEVINFO_DATA),
]
setupapi.SetupDiGetDeviceInterfaceDetailW.restype = wintypes.BOOL

setupapi.SetupDiDestroyDeviceInfoList.argtypes = [ctypes.c_void_p]
setupapi.SetupDiDestroyDeviceInfoList.restype = wintypes.BOOL

# HID signatures
hid.HidD_GetHidGuid.argtypes = [ctypes.POINTER(GUID)]
hid.HidD_GetHidGuid.restype = None

hid.HidD_GetAttributes.argtypes = [ctypes.c_void_p, ctypes.POINTER(HIDD_ATTRIBUTES)]
hid.HidD_GetAttributes.restype = wintypes.BOOLEAN

hid.HidD_GetManufacturerString.argtypes = [ctypes.c_void_p, ctypes.c_void_p, wintypes.ULONG]
hid.HidD_GetManufacturerString.restype = wintypes.BOOLEAN

hid.HidD_GetProductString.argtypes = [ctypes.c_void_p, ctypes.c_void_p, wintypes.ULONG]
hid.HidD_GetProductString.restype = wintypes.BOOLEAN

hid.HidD_GetSerialNumberString.argtypes = [ctypes.c_void_p, ctypes.c_void_p, wintypes.ULONG]
hid.HidD_GetSerialNumberString.restype = wintypes.BOOLEAN

hid.HidD_GetPreparsedData.argtypes = [ctypes.c_void_p, ctypes.POINTER(ctypes.c_void_p)]
hid.HidD_GetPreparsedData.restype = wintypes.BOOLEAN

hid.HidD_FreePreparsedData.argtypes = [ctypes.c_void_p]
hid.HidD_FreePreparsedData.restype = wintypes.BOOLEAN

hid.HidP_GetCaps.argtypes = [ctypes.c_void_p, ctypes.POINTER(HIDP_CAPS)]
hid.HidP_GetCaps.restype = wintypes.LONG

# Kernel32 signatures
kernel32.CreateFileW.argtypes = [
    wintypes.LPCWSTR,
    wintypes.DWORD,
    wintypes.DWORD,
    ctypes.c_void_p,
    wintypes.DWORD,
    wintypes.DWORD,
    ctypes.c_void_p,
]
kernel32.CreateFileW.restype = ctypes.c_void_p

kernel32.CloseHandle.argtypes = [ctypes.c_void_p]
kernel32.CloseHandle.restype = wintypes.BOOL


def get_reg_prop(hdevinfo: int, devinfo: SP_DEVINFO_DATA, prop: int) -> str:
    reg_type = wintypes.DWORD(0)
    needed = wintypes.DWORD(0)
    setupapi.SetupDiGetDeviceRegistryPropertyW(
        hdevinfo, ctypes.byref(devinfo), prop, ctypes.byref(reg_type), None, 0, ctypes.byref(needed)
    )
    if needed.value == 0:
        return ""
    buf = ctypes.create_string_buffer(needed.value)
    if not setupapi.SetupDiGetDeviceRegistryPropertyW(
        hdevinfo, ctypes.byref(devinfo), prop, ctypes.byref(reg_type), buf, needed.value, ctypes.byref(needed)
    ):
        return ""
    text = buf.raw.decode("utf-16-le", errors="ignore").rstrip("\x00")
    # MULTI_SZ uses \x00 between strings
    return " | ".join(s for s in text.split("\x00") if s)


def get_instance_id(hdevinfo: int, devinfo: SP_DEVINFO_DATA) -> str:
    needed = wintypes.DWORD(0)
    setupapi.SetupDiGetDeviceInstanceIdW(hdevinfo, ctypes.byref(devinfo), None, 0, ctypes.byref(needed))
    if needed.value == 0:
        return ""
    buf = ctypes.create_unicode_buffer(needed.value)
    if not setupapi.SetupDiGetDeviceInstanceIdW(hdevinfo, ctypes.byref(devinfo), buf, needed.value, ctypes.byref(needed)):
        return ""
    return buf.value


def enumerate_enumerator(enumerator: str) -> list[dict[str, str]]:
    hdevinfo = setupapi.SetupDiGetClassDevsW(None, enumerator, None, DIGCF_ALLCLASSES | DIGCF_PRESENT)
    if hdevinfo == INVALID_HANDLE_VALUE or not hdevinfo:
        return []
    devices: list[dict[str, str]] = []
    try:
        idx = 0
        while True:
            devinfo = SP_DEVINFO_DATA()
            devinfo.cbSize = ctypes.sizeof(SP_DEVINFO_DATA)
            if not setupapi.SetupDiEnumDeviceInfo(hdevinfo, idx, ctypes.byref(devinfo)):
                break
            idx += 1
            devices.append(
                {
                    "instance_id": get_instance_id(hdevinfo, devinfo),
                    "desc": get_reg_prop(hdevinfo, devinfo, SPDRP_DEVICEDESC),
                    "friendly": get_reg_prop(hdevinfo, devinfo, SPDRP_FRIENDLYNAME),
                    "class": get_reg_prop(hdevinfo, devinfo, SPDRP_CLASS),
                    "mfg": get_reg_prop(hdevinfo, devinfo, SPDRP_MFG),
                    "service": get_reg_prop(hdevinfo, devinfo, SPDRP_SERVICE),
                    "hwid": get_reg_prop(hdevinfo, devinfo, SPDRP_HARDWAREID),
                    "compat": get_reg_prop(hdevinfo, devinfo, SPDRP_COMPATIBLEIDS),
                }
            )
    finally:
        setupapi.SetupDiDestroyDeviceInfoList(hdevinfo)
    return devices


def get_hid_string(func, handle: int) -> str:
    buf = ctypes.create_unicode_buffer(256)
    if func(handle, buf, ctypes.sizeof(buf)):
        return buf.value.strip()
    return ""


def enumerate_hid_interfaces() -> list[dict[str, object]]:
    hid_guid = GUID()
    hid.HidD_GetHidGuid(ctypes.byref(hid_guid))
    hdevinfo = setupapi.SetupDiGetClassDevsW(
        ctypes.byref(hid_guid), None, None, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE
    )
    if hdevinfo == INVALID_HANDLE_VALUE or not hdevinfo:
        return []
    results: list[dict[str, object]] = []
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
            if needed.value == 0:
                continue

            buf = ctypes.create_string_buffer(needed.value)
            cb_size = 8 if ctypes.sizeof(ctypes.c_void_p) == 8 else 6
            ctypes.memmove(buf, ctypes.byref(wintypes.DWORD(cb_size)), 4)

            if not setupapi.SetupDiGetDeviceInterfaceDetailW(
                hdevinfo, ctypes.byref(ifdata), buf, needed.value, ctypes.byref(needed), None
            ):
                continue

            device_path = buf.raw[4:].decode("utf-16-le", errors="ignore").split("\x00", 1)[0]
            info: dict[str, object] = {"path": device_path}

            handle = kernel32.CreateFileW(
                device_path,
                0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                0,
                None,
            )
            if handle and handle != INVALID_HANDLE_VALUE:
                try:
                    attrs = HIDD_ATTRIBUTES()
                    attrs.Size = ctypes.sizeof(HIDD_ATTRIBUTES)
                    if hid.HidD_GetAttributes(handle, ctypes.byref(attrs)):
                        info["vid"] = f"0x{attrs.VendorID:04X}"
                        info["pid"] = f"0x{attrs.ProductID:04X}"
                        info["ver"] = f"0x{attrs.VersionNumber:04X}"
                    info["manufacturer"] = get_hid_string(hid.HidD_GetManufacturerString, handle)
                    info["product"] = get_hid_string(hid.HidD_GetProductString, handle)
                    info["serial"] = get_hid_string(hid.HidD_GetSerialNumberString, handle)

                    preparsed = ctypes.c_void_p()
                    if hid.HidD_GetPreparsedData(handle, ctypes.byref(preparsed)):
                        try:
                            caps = HIDP_CAPS()
                            if hid.HidP_GetCaps(preparsed, ctypes.byref(caps)) == 0x00110000:
                                info["usage_page"] = f"0x{caps.UsagePage:04X}"
                                info["usage"] = f"0x{caps.Usage:04X}"
                                info["in_len"] = caps.InputReportByteLength
                                info["out_len"] = caps.OutputReportByteLength
                                info["feat_len"] = caps.FeatureReportByteLength
                        finally:
                            hid.HidD_FreePreparsedData(preparsed)
                finally:
                    kernel32.CloseHandle(handle)
            else:
                info["open_error"] = ctypes.get_last_error()

            results.append(info)
    finally:
        setupapi.SetupDiDestroyDeviceInfoList(hdevinfo)
    return results


def is_interesting(text: str) -> bool:
    return bool(re.search(r"shanling|up6|up5|up4|xmos|20b1|qcc|eddict|audio|dac|dfu", text, re.IGNORECASE))


def main() -> None:
    show_all = "--all" in sys.argv

    print("=== 1. USB Devices (SetupAPI) ===")
    usb_devs = enumerate_enumerator("USB")
    print(f"Total present USB device nodes: {len(usb_devs)}")
    matched_vids: set[str] = set()
    for d in usb_devs:
        blob = " ".join(d.values())
        if is_interesting(blob):
            m = re.search(r"VID_([0-9A-Fa-f]{4})", d["instance_id"])
            if m:
                matched_vids.add(m.group(1).upper())

    for d in usb_devs:
        blob = " ".join(d.values())
        vid_hit = any(f"VID_{v}" in d["instance_id"].upper() for v in matched_vids)
        if show_all or is_interesting(blob) or vid_hit:
            print(f"- {d['instance_id']}")
            print(
                f"    Desc={d['desc']!r} | Friendly={d['friendly']!r} | "
                f"Class={d['class']!r} | Service={d['service']!r} | Mfg={d['mfg']!r}"
            )
            print(f"    Compat={d['compat']}")

    print("\n=== 2. Active HID Interfaces (hid.dll) ===")
    hid_devs = enumerate_hid_interfaces()
    print(f"Total active HID interfaces: {len(hid_devs)}")
    for h in hid_devs:
        blob = " ".join(str(v) for v in h.values())
        vid_hit = any(f"VID_{v}" in str(h.get("path", "")).upper() for v in matched_vids)
        usage_page = str(h.get("usage_page", ""))
        is_vendor = usage_page.startswith("0xFF") or usage_page.startswith("0x00")
        if show_all or is_interesting(blob) or vid_hit or is_vendor:
            print(
                f"- VID={h.get('vid')} PID={h.get('pid')} "
                f"Mfg={h.get('manufacturer')!r} Prod={h.get('product')!r} "
                f"UsagePage={h.get('usage_page')} Usage={h.get('usage')} "
                f"In={h.get('in_len')} Out={h.get('out_len')} Feat={h.get('feat_len')}"
            )
            print(f"    Path={h.get('path')}")
            if "open_error" in h:
                print(f"    OpenError={h['open_error']}")

    print("\n=== 3. Bluetooth / BLE Devices (BTHENUM / BTHLE / BTHLEDEVICE) ===")
    for enum_name in ("BTHENUM", "BTHLE", "BTHLEDEVICE"):
        devs = enumerate_enumerator(enum_name)
        print(f"[{enum_name}] total={len(devs)}")
        for d in devs:
            blob = " ".join(d.values())
            if show_all or is_interesting(blob):
                print(f"- {d['instance_id']}")
                print(
                    f"    Desc={d['desc']!r} | Friendly={d['friendly']!r} | "
                    f"Class={d['class']!r} | Service={d['service']!r}"
                )


if __name__ == "__main__":
    main()
