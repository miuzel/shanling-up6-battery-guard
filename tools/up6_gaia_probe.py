"""Shanling UP6 Qualcomm GAIA (BR/EDR RFCOMM) probe & control CLI.

Protocol reverse-engineered from Eddict Player 2.3.8 (AmyUp6StateFragment + MainGaiaManager):
  - Transport: Bluetooth Classic RFCOMM
      * GAIA UUID: 00001107-d102-11e1-9b23-00025b00a5a5
      * SPP  UUID: 00001101-0000-1000-8000-00805f9b34fb
  - Frame (GaiaPacketBREDR, Big-Endian, no checksum):
      [0xFF] [0x01] [0x00] [payload_len] [vendor_hi] [vendor_lo] [cmd_hi] [cmd_lo] [payload...]
      Vendor ID = 0x000A (Qualcomm)
  - Commands:
      * 0x0300: Get API version           -> ACK payload[1..3] = major, minor, patch
      * 0x0302: Get battery voltage (mV)  -> ACK payload[1..2] = uint16 BE millivolts
      * 0x0284: Get charging switch state -> ACK payload[1]    = 1 (ON) / 0 (OFF)
      * 0x0204: Set charging switch       -> payload [1] (ON) / [0] (OFF)
"""

from __future__ import annotations

import argparse
import ctypes
from ctypes import wintypes
import struct
import sys
import uuid

from probe_bt_classic import list_bt_devices

AF_BTH = 32
SOCK_STREAM = 1
BTHPROTO_RFCOMM = 3
INVALID_SOCKET = ctypes.c_size_t(-1).value
SOL_SOCKET = 0xFFFF
SO_RCVTIMEO = 0x1006
SO_SNDTIMEO = 0x1005

GAIA_VENDOR_ID = 0x000A
CMD_GET_API_VERSION = 0x0300
CMD_GET_BATTERY_LEVEL = 0x0302
CMD_GET_CHARGING_SWITCH = 0x0284
CMD_SET_CHARGING_SWITCH = 0x0204
CMD_ACK_MASK = 0x8000

UUID_GAIA = uuid.UUID("00001107-d102-11e1-9b23-00025b00a5a5")
UUID_SPP = uuid.UUID("00001101-0000-1000-8000-00805f9b34fb")


class GUID(ctypes.Structure):
    _fields_ = [
        ("Data1", wintypes.DWORD),
        ("Data2", wintypes.WORD),
        ("Data3", wintypes.WORD),
        ("Data4", ctypes.c_ubyte * 8),
    ]

    @classmethod
    def from_uuid(cls, u: uuid.UUID) -> "GUID":
        b = u.bytes_le
        d1, d2, d3 = struct.unpack_from("<IHH", b, 0)
        d4 = (ctypes.c_ubyte * 8)(*b[8:16])
        return cls(d1, d2, d3, d4)


class SOCKADDR_BTH(ctypes.Structure):
    _pack_ = 1
    _fields_ = [
        ("addressFamily", wintypes.USHORT),
        ("btAddr", ctypes.c_uint64),
        ("serviceClassId", GUID),
        ("port", wintypes.ULONG),
    ]


class WSADATA(ctypes.Structure):
    _fields_ = [
        ("wVersion", wintypes.WORD),
        ("wHighVersion", wintypes.WORD),
        ("iMaxSockets", wintypes.USHORT),
        ("iMaxUdpDg", wintypes.USHORT),
        ("lpVendorInfo", ctypes.c_char_p),
        ("szDescription", ctypes.c_char * 257),
        ("szSystemStatus", ctypes.c_char * 129),
    ]


ws2 = ctypes.WinDLL("ws2_32.dll", use_last_error=True)
ws2.WSAStartup.argtypes = [wintypes.WORD, ctypes.POINTER(WSADATA)]
ws2.WSAStartup.restype = ctypes.c_int
ws2.WSACleanup.argtypes = []
ws2.WSACleanup.restype = ctypes.c_int
ws2.WSAGetLastError.argtypes = []
ws2.WSAGetLastError.restype = ctypes.c_int
ws2.socket.argtypes = [ctypes.c_int, ctypes.c_int, ctypes.c_int]
ws2.socket.restype = ctypes.c_size_t
ws2.connect.argtypes = [ctypes.c_size_t, ctypes.c_void_p, ctypes.c_int]
ws2.connect.restype = ctypes.c_int
ws2.send.argtypes = [ctypes.c_size_t, ctypes.c_char_p, ctypes.c_int, ctypes.c_int]
ws2.send.restype = ctypes.c_int
ws2.recv.argtypes = [ctypes.c_size_t, ctypes.c_char_p, ctypes.c_int, ctypes.c_int]
ws2.recv.restype = ctypes.c_int
ws2.setsockopt.argtypes = [ctypes.c_size_t, ctypes.c_int, ctypes.c_int, ctypes.c_void_p, ctypes.c_int]
ws2.setsockopt.restype = ctypes.c_int
ws2.closesocket.argtypes = [ctypes.c_size_t]
ws2.closesocket.restype = ctypes.c_int


def parse_mac(mac_str: str) -> int:
    clean = mac_str.replace(":", "").replace("-", "").strip()
    if len(clean) != 12:
        raise ValueError(f"Invalid Bluetooth MAC: {mac_str!r}")
    return int(clean, 16)


def build_gaia_packet(cmd_id: int, payload: bytes = b"", vendor_id: int = GAIA_VENDOR_ID) -> bytes:
    header = struct.pack(">BBBBHH", 0xFF, 0x01, 0x00, len(payload), vendor_id, cmd_id)
    return header + payload


def parse_gaia_packets(buf: bytes) -> tuple[list[tuple[int, int, bytes]], bytes]:
    """Parse one or more GAIA BR/EDR frames from a stream buffer."""
    packets: list[tuple[int, int, bytes]] = []
    i = 0
    n = len(buf)
    while i < n:
        if buf[i] != 0xFF:
            i += 1
            continue
        if i + 8 > n:
            break
        version = buf[i + 1]
        flags = buf[i + 2]
        plen = buf[i + 3]
        has_chk = 1 if (flags & 0x01) else 0
        total = 8 + plen + has_chk
        if version != 0x01:
            i += 1
            continue
        if i + total > n:
            break
        vendor_id, cmd_id = struct.unpack_from(">HH", buf, i + 4)
        payload = buf[i + 8 : i + 8 + plen]
        packets.append((vendor_id, cmd_id, payload))
        i += total
    return packets, buf[i:]


class Up6GaiaClient:
    def __init__(self, bt_addr: int, timeout_ms: int = 3000) -> None:
        self.bt_addr = bt_addr
        self.timeout_ms = timeout_ms
        self.sock: int = INVALID_SOCKET
        self._rx_buf = b""

    def connect(self) -> uuid.UUID:
        wsa = WSADATA()
        rc = ws2.WSAStartup(0x0202, ctypes.byref(wsa))
        if rc != 0:
            raise OSError(f"WSAStartup failed: {rc}")

        last_err = 0
        for svc_uuid in (UUID_GAIA, UUID_SPP):
            s = ws2.socket(AF_BTH, SOCK_STREAM, BTHPROTO_RFCOMM)
            if s == INVALID_SOCKET:
                last_err = ws2.WSAGetLastError()
                continue
            timeout = wintypes.DWORD(self.timeout_ms)
            ws2.setsockopt(s, SOL_SOCKET, SO_RCVTIMEO, ctypes.byref(timeout), ctypes.sizeof(timeout))
            ws2.setsockopt(s, SOL_SOCKET, SO_SNDTIMEO, ctypes.byref(timeout), ctypes.sizeof(timeout))

            sa = SOCKADDR_BTH(
                addressFamily=AF_BTH,
                btAddr=self.bt_addr,
                serviceClassId=GUID.from_uuid(svc_uuid),
                port=0,
            )
            if ws2.connect(s, ctypes.byref(sa), ctypes.sizeof(sa)) == 0:
                self.sock = s
                return svc_uuid
            last_err = ws2.WSAGetLastError()
            ws2.closesocket(s)

        ws2.WSACleanup()
        raise OSError(f"Failed to connect RFCOMM (GAIA/SPP) to {self.bt_addr:012X}: WSAError={last_err}")

    def close(self) -> None:
        if self.sock != INVALID_SOCKET:
            ws2.closesocket(self.sock)
            self.sock = INVALID_SOCKET
            ws2.WSACleanup()

    def request(self, cmd_id: int, payload: bytes = b"") -> bytes:
        pkt = build_gaia_packet(cmd_id, payload)
        sent = ws2.send(self.sock, pkt, len(pkt), 0)
        if sent != len(pkt):
            raise OSError(f"send failed: sent={sent}, WSAError={ws2.WSAGetLastError()}")

        expected_ack = cmd_id | CMD_ACK_MASK
        buf = ctypes.create_string_buffer(512)
        for _ in range(10):
            n = ws2.recv(self.sock, buf, 512, 0)
            if n <= 0:
                raise TimeoutError(f"recv failed/timeout waiting for ACK 0x{expected_ack:04X}: WSAError={ws2.WSAGetLastError()}")
            self._rx_buf += buf.raw[:n]
            packets, self._rx_buf = parse_gaia_packets(self._rx_buf)
            for vendor_id, rcmd, rpayload in packets:
                if vendor_id == GAIA_VENDOR_ID and rcmd == expected_ack:
                    return rpayload
        raise TimeoutError(f"Did not receive ACK 0x{expected_ack:04X}")

    def get_api_version(self) -> tuple[int, int, int]:
        p = self.request(CMD_GET_API_VERSION)
        if len(p) < 4 or p[0] != 0:
            raise RuntimeError(f"API version error payload={p.hex(' ')}")
        return p[1], p[2], p[3]

    def get_battery_mv(self) -> int:
        p = self.request(CMD_GET_BATTERY_LEVEL)
        if len(p) < 3 or p[0] != 0:
            raise RuntimeError(f"Battery error payload={p.hex(' ')}")
        return struct.unpack_from(">H", p, 1)[0]

    def get_charging_switch(self) -> bool:
        p = self.request(CMD_GET_CHARGING_SWITCH)
        if len(p) < 2 or p[0] != 0:
            raise RuntimeError(f"Charging state error payload={p.hex(' ')}")
        return p[1] == 1

    def set_charging_switch(self, enabled: bool) -> bool:
        p = self.request(CMD_SET_CHARGING_SWITCH, bytes([1 if enabled else 0]))
        if len(p) < 1 or p[0] != 0:
            raise RuntimeError(f"Set charging failed payload={p.hex(' ')}")
        return self.get_charging_switch()


def find_up6_mac(explicit_mac: str | None) -> tuple[str, int]:
    if explicit_mac:
        return explicit_mac, parse_mac(explicit_mac)
    devs = list_bt_devices(inquiry=False)
    for d in devs:
        name = str(d["name"])
        if "up6" in name.lower() or "shanling" in name.lower():
            return name, parse_mac(str(d["mac"]))
    raise RuntimeError(
        "未在 Windows 已配对蓝牙设备中找到 Shanling UP6。请先在 Windows 蓝牙设置中与 UP6 配对（无需将其设为蓝牙音频输出，USB 音频不受影响）。"
    )


def main() -> None:
    parser = argparse.ArgumentParser(description="Shanling UP6 GAIA Battery & Charging CLI")
    parser.add_argument("--mac", help="Bluetooth MAC address of UP6 (e.g. AA:BB:CC:DD:EE:FF)")
    parser.add_argument("--charge", choices=["on", "off"], help="Turn USB charging switch ON or OFF")
    args = parser.parse_args()

    label, addr = find_up6_mac(args.mac)
    print(f"Connecting to {label} ({addr:012X})...")
    client = Up6GaiaClient(addr)
    used_uuid = client.connect()
    try:
        print(f"Connected via RFCOMM UUID {used_uuid}")
        ver = client.get_api_version()
        mv = client.get_battery_mv()
        charging = client.get_charging_switch()
        print(f"API Version:     {ver[0]}.{ver[1]}.{ver[2]}")
        print(f"Battery Voltage: {mv} mV ({mv / 1000:.3f} V)")
        print(f"Charging Switch: {'ON' if charging else 'OFF'}")

        if args.charge is not None:
            target = args.charge == "on"
            new_state = client.set_charging_switch(target)
            print(f"-> Set Charging Switch to {'ON' if target else 'OFF'} | Verified: {'ON' if new_state else 'OFF'}")
    finally:
        client.close()


if __name__ == "__main__":
    main()
