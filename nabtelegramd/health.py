"""
Health of the rabbit for the /etat command: system figures read from /proc,
/sys and the DietPi files, and their French summary (no database).
"""

from __future__ import annotations

import datetime
import shutil
import subprocess
from pathlib import Path

ROOT = Path("/")
PYNAB_DIR = Path(__file__).resolve().parent.parent


def _read(path: Path) -> str | None:
    try:
        return path.read_text().strip()
    except OSError:
        return None


def _meminfo(text: str) -> dict[str, int]:
    """kB values of /proc/meminfo."""
    values = {}
    for line in text.splitlines():
        key, _, rest = line.partition(":")
        parts = rest.split()
        if parts and parts[0].isdigit():
            values[key] = int(parts[0])
    return values


def _wifi_quality(text: str) -> int | None:
    """
    Link quality of wlan0 in /proc/net/wireless, as a percentage (the
    driver reports it out of 70).
    """
    for line in text.splitlines():
        if line.strip().startswith("wlan0:"):
            fields = line.split()
            try:
                return round(float(fields[2].rstrip(".")) * 100 / 70)
            except (IndexError, ValueError):
                return None
    return None


def _dietpi_version(text: str) -> str | None:
    values = {}
    for line in text.splitlines():
        key, _, value = line.partition("=")
        values[key] = value.strip("'")
    try:
        return "{}.{}.{}".format(
            values["G_DIETPI_VERSION_CORE"],
            values["G_DIETPI_VERSION_SUB"],
            values["G_DIETPI_VERSION_RC"],
        )
    except KeyError:
        return None


def _pynab_version(pynab_dir: Path) -> str | None:
    """Last commit of pynab, e.g. "494e1d6 (2026-11-28)"."""
    try:
        result = subprocess.run(
            [
                "git",
                # The daemon runs as root, the repository belongs to the
                # user who installed pynab: git would refuse to read it.
                "-c",
                f"safe.directory={pynab_dir}",
                "-C",
                str(pynab_dir),
                "log",
                "-1",
                "--format=%h (%cs)",
            ],
            capture_output=True,
            text=True,
            check=False,
            timeout=10,
        )
    except (OSError, subprocess.TimeoutExpired):
        return None
    return result.stdout.strip() or None


def read_health(root: Path = ROOT, pynab_dir: Path = PYNAB_DIR) -> dict:
    """Figures of the rabbit; a figure that cannot be read is None."""
    uptime = _read(root / "proc/uptime")
    load = _read(root / "proc/loadavg")
    memory = _meminfo(_read(root / "proc/meminfo") or "")
    temperature = _read(root / "sys/class/thermal/thermal_zone0/temp")
    apt_updates = _read(root / "run/dietpi/.apt_updates")
    try:
        disk = shutil.disk_usage(root)
    except OSError:
        disk = None
    return {
        "uptime_s": float(uptime.split()[0]) if uptime else None,
        "load": load.split()[:3] if load else None,
        "memory_total_kb": memory.get("MemTotal"),
        "memory_available_kb": memory.get("MemAvailable"),
        "disk_total": disk.total if disk else None,
        "disk_free": disk.free if disk else None,
        "temperature_c": (
            int(temperature) / 1000
            if temperature and temperature.isdigit()
            else None
        ),
        "wifi_quality": _wifi_quality(_read(root / "proc/net/wireless") or ""),
        "dietpi_version": _dietpi_version(
            _read(root / "boot/dietpi/.version") or ""
        ),
        # Written by DietPi when a new version is available.
        "dietpi_update": _read(root / "run/dietpi/.update_available"),
        "apt_updates": (
            int(apt_updates) if apt_updates and apt_updates.isdigit() else None
        ),
        "pynab_version": _pynab_version(pynab_dir),
    }


def _duration(seconds: float) -> str:
    delta = datetime.timedelta(seconds=int(seconds))
    hours, rest = divmod(delta.seconds, 3600)
    minutes = rest // 60
    if delta.days:
        return f"{delta.days} j {hours} h"
    return f"{hours} h {minutes:02d}"


def format_health(health: dict, name: str, state: str | None) -> str:
    """French summary sent by the bot."""
    states = {
        "idle": "réveillé",
        "asleep": "endormi",
        "playing": "en train de jouer",
        "recording": "à l'écoute",
        "interactive": "occupé",
    }
    lines = [f"🐰 {name}"]
    if state:
        lines.append(f"État : {states.get(state, state)}")
    if health["uptime_s"] is not None:
        lines.append(f"Allumé depuis : {_duration(health['uptime_s'])}")
    if health["load"]:
        lines.append(f"Charge : {' / '.join(health['load'])}")
    if health["memory_total_kb"] and health["memory_available_kb"]:
        used = health["memory_total_kb"] - health["memory_available_kb"]
        lines.append(
            f"Mémoire : {used // 1024} / "
            f"{health['memory_total_kb'] // 1024} Mo utilisés"
        )
    if health["disk_total"]:
        lines.append(
            f"Carte SD : {health['disk_free'] / 1e9:.1f} Go libres "
            f"sur {health['disk_total'] / 1e9:.1f}"
        )
    if health["temperature_c"] is not None:
        lines.append(f"Température : {health['temperature_c']:.0f} °C")
    if health["wifi_quality"] is not None:
        lines.append(f"Wi-Fi : {health['wifi_quality']} %")
    if health["dietpi_version"]:
        update = health["dietpi_update"]
        lines.append(
            f"DietPi {health['dietpi_version']}"
            + (f" (mise à jour disponible : {update})" if update else "")
        )
    if health["apt_updates"]:
        lines.append(f"Paquets à mettre à jour : {health['apt_updates']}")
    if health["pynab_version"]:
        lines.append(f"pynab : {health['pynab_version']}")
    return "\n".join(lines)
