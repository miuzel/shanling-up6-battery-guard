"""Inspect all USB interfaces and detailed HID Report Capabilities for Shanling (VID_20B1)."""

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
    HIDD_ATTRIBUTES,
    HIDP_CAPS,
    INVALID_HANDLE_VALUE,
    OPEN_EXISTING,
    SP_DEVICE_INTERFACE_DATA,
    enumerate_enumerator,
    get_hid_string,
    hid,
    kernel32,
    setupapi,
)

HIDP_STATUS_SUCCESS = 0x00110000
HidP_Input = 0
HidP_Output = 1
HidP_Feature = 2


class _RANGE(ctypes.Structure):
    _fields_ = [
        ("UsageMin", wintypes.USHORT),
        ("UsageMax", wintypes.USHORT),
        ("StringMin", wintypes.USHORT),
        ("StringMax", wintypes.USHORT),
        ("DesignatorMin", wintypes.USHORT),
        ("DesignatorMax", wintypes.USHORT),
        ("DataIndexMin", wintypes.USHORT),
        ("DataIndexMax", wintypes.USHORT),
    ]


class _NOT_RANGE(ctypes.Structure):
    _fields_ = [
        ("Usage", wintypes.USHORT),
        ("Reserved1", wintypes.USHORT),
        ("StringIndex", wintypes.USHORT),
        ("Reserved2", wintypes.USHORT),
        ("DesignatorIndex", wintypes.USHORT),
        ("Reserved3", wintypes.USHORT),
        ("DataIndex", wintypes.USHORT),
        ("Reserved4", wintypes.USHORT),
    ]


class _CAPS_UNION(ctypes.Union):
    _fields_ = [("Range", _RANGE), ("NotRange", _NOT_RANGE)]


class HIDP_VALUE_CAPS(ctypes.Structure):
    _fields_ = [
        ("UsagePage", wintypes.USHORT),
        ("ReportID", ctypes.c_ubyte),
        ("IsAlias", wintypes.BOOLEAN),
        ("BitField", wintypes.USHORT),
        ("LinkCollection", wintypes.USHORT),
        ("LinkUsage", wintypes.USHORT),
        ("LinkUsagePage", wintypes.USHORT),
        ("IsRange", wintypes.BOOLEAN),
        ("IsStringRange", wintypes.BOOLEAN),
        ("IsDesignatorRange", wintypes.BOOLEAN),
        ("IsAbsolute", wintypes.BOOLEAN),
        ("HasNull", wintypes.BOOLEAN),
        ("Reserved", ctypes.c_ubyte),
        ("BitSize", wintypes.USHORT),
        ("ReportCount", wintypes.USHORT),
        ("Reserved2", wintypes.USHORT * 5),
        ("UnitsExp", wintypes.ULONG),
        ("Units", wintypes.ULONG),
        ("LogicalMin", wintypes.LONG),
        ("LogicalMax", wintypes.LONG),
        ("PhysicalMin", wintypes.LONG),
        ("PhysicalMax", wintypes.LONG),
        ("u", _CAPS_UNION),
    ]


class HIDP_BUTTON_CAPS(ctypes.Structure):
    _fields_ = [
        ("UsagePage", wintypes.USHORT),
        ("ReportID", ctypes.c_ubyte),
        ("IsAlias", wintypes.BOOLEAN),
        ("BitField", wintypes.USHORT),
        ("LinkCollection", wintypes.USHORT),
        ("LinkUsage", wintypes.USHORT),
        ("LinkUsagePage", wintypes.USHORT),
        ("IsRange", wintypes.BOOLEAN),
        ("IsStringRange", wintypes.BOOLEAN),
        ("IsDesignatorRange", wintypes.BOOLEAN),
        ("IsAbsolute", wintypes.BOOLEAN),
        ("ReportCount", wintypes.USHORT),
        ("Reserved2", wintypes.USHORT),
        ("Reserved", wintypes.ULONG * 9),
        ("u", _CAPS_UNION),
    ]


hid.HidP_GetValueCaps.argtypes = [
    ctypes.c_int,
    ctypes.POINTER(HIDP_VALUE_CAPS),
    ctypes.POINTER(wintypes.USHORT),
    ctypes.c_void_p,
]
hid.HidP_GetValueCaps.restype = wintypes.LONG

hid.HidP_GetButtonCaps.argtypes = [
    ctypes.c_int,
    ctypes.POINTER(HIDP_BUTTON_CAPS),
    ctypes.POINTER(wintypes.USHORT),
    ctypes.c_void_p,
]
hid.HidP_GetButtonCaps.restype = wintypes.LONG


def dump_caps(preparsed: ctypes.c_void_p, caps: HIDP_CAPS) -> None:
    report_types = [
        ("Input", HidP_Input, caps.NumberInputValueCaps, caps.NumberInputButtonCaps),
        ("Output", HidP_Output, caps.NumberOutputValueCaps, caps.NumberOutputButtonCaps),
        ("Feature", HidP_Feature, caps.NumberFeatureValueCaps, caps.NumberFeatureButtonCaps),
    ]
    for name, rtype, n_val, n_btn in report_types:
        if n_val > 0:
            arr = (HIDP_VALUE_CAPS * n_val)()
            length = wintypes.USHORT(n_val)
            status = hid.HidP_GetValueCaps(rtype, arr, ctypes.byref(length), preparsed)
            if status == HIDP_STATUS_SUCCESS:
                for i in range(length.value):
                    vc = arr[i]
                    if vc.IsRange:
                        usage_str = f"0x{vc.u.Range.UsageMin:04X}..0x{vc.u.Range.UsageMax:04X}"
                    else:
                        usage_str = f"0x{vc.u.NotRange.Usage:04X}"
                    print(
                        f"      [{name} Value] ReportID=0x{vc.ReportID:02X} "
                        f"UsagePage=0x{vc.UsagePage:04X} Usage={usage_str} "
                        f"BitSize={vc.BitSize} Count={vc.ReportCount} "
                        f"Log=[{vc.LogicalMin}..{vc.LogicalMax}]"
                    )
        if n_btn > 0:
            arr_b = (HIDP_BUTTON_CAPS * n_btn)()
            length_b = wintypes.USHORT(n_btn)
            status = hid.HidP_GetButtonCaps(rtype, arr_b, ctypes.byref(length_b), preparsed)
            if status == HIDP_STATUS_SUCCESS:
                for i in range(length_b.value):
                    bc = arr_b[i]
                    if bc.IsRange:
                        usage_str = f"0x{bc.u.Range.UsageMin:04X}..0x{bc.u.Range.UsageMax:04X}"
                    else:
                        usage_str = f"0x{bc.u.NotRange.Usage:04X}"
                    print(
                        f"      [{name} Button] ReportID=0x{bc.ReportID:02X} "
                        f"UsagePage=0x{bc.UsagePage:04X} Usage={usage_str}"
                    )


def main() -> None:
    vid_filter = sys.argv[1].lower() if len(sys.argv) > 1 else "vid_20b1"

    print(f"=== All HID/USB PnP nodes matching {vid_filter!r} ===")
    for enum_name in ("USB", "HID", "SWD", "SOUNDWIRE", "MEDIA"):
        for d in enumerate_enumerator(enum_name):
            blob = " ".join(d.values()).lower()
            if vid_filter in blob or "shanling" in blob:
                print(
                    f"[{enum_name}] {d['instance_id']}\n"
                    f"    Desc={d['desc']!r} Friendly={d['friendly']!r} "
                    f"Class={d['class']!r} Service={d['service']!r}"
                )

    print(f"\n=== Detailed HID Interface Inspection ({vid_filter}) ===")
    hid_guid = GUID()
    hid.HidD_GetHidGuid(ctypes.byref(hid_guid))
    hdevinfo = setupapi.SetupDiGetClassDevsW(
        ctypes.byref(hid_guid), None, None, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE
    )
    if hdevinfo == INVALID_HANDLE_VALUE or not hdevinfo:
        print("Failed to open HID device info list")
        return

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

            path = buf.raw[4:].decode("utf-16-le", errors="ignore").split("\x00", 1)[0]
            if vid_filter not in path.lower():
                continue

            print(f"\nHID Path: {path}")
            handle = kernel32.CreateFileW(
                path, 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, 0, None
            )
            if not handle or handle == INVALID_HANDLE_VALUE:
                print(f"  CreateFileW(access=0) failed: winerror={ctypes.get_last_error()}")
                continue

            try:
                attrs = HIDD_ATTRIBUTES()
                attrs.Size = ctypes.sizeof(HIDD_ATTRIBUTES)
                if hid.HidD_GetAttributes(handle, ctypes.byref(attrs)):
                    print(
                        f"  VID=0x{attrs.VendorID:04X} PID=0x{attrs.ProductID:04X} "
                        f"Version=0x{attrs.VersionNumber:04X}"
                    )
                print(f"  Manufacturer: {get_hid_string(hid.HidD_GetManufacturerString, handle)!r}")
                print(f"  Product:      {get_hid_string(hid.HidD_GetProductString, handle)!r}")
                print(f"  Serial:       {get_hid_string(hid.HidD_GetSerialNumberString, handle)!r}")

                preparsed = ctypes.c_void_p()
                if hid.HidD_GetPreparsedData(handle, ctypes.byref(preparsed)):
                    try:
                        caps = HIDP_CAPS()
                        if hid.HidP_GetCaps(preparsed, ctypes.byref(caps)) == HIDP_STATUS_SUCCESS:
                            print(
                                f"  UsagePage=0x{caps.UsagePage:04X} Usage=0x{caps.Usage:04X} "
                                f"InLen={caps.InputReportByteLength} "
                                f"OutLen={caps.OutputReportByteLength} "
                                f"FeatLen={caps.FeatureReportByteLength}"
                            )
                            dump_caps(preparsed, caps)
                    finally:
                        hid.HidD_FreePreparsedData(preparsed)
            finally:
                kernel32.CloseHandle(handle)
    finally:
        setupapi.SetupDiDestroyDeviceInfoList(hdevinfo)


if __name__ == "__main__":
    main()
