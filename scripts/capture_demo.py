#!/usr/bin/env python3
import argparse
import codecs
import fcntl
import os
import pty
import re
import select
import signal
import struct
import subprocess
import sys
import tempfile
import termios
import time
import xml.etree.ElementTree as ET
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parent.parent
ASSETS = ROOT / "assets"
COLS = 100
ROWS = 30
FPS = 8
TUI_SECONDS = 8.0
TOTAL_SECONDS = 30.0
FONT_SIZE = 16
CELL_W = 10
CELL_H = 20
PAD = 24
TITLE_H = 42
FONT_PATHS = {
    False: [
        "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
        "/usr/share/fonts/truetype/liberation2/LiberationMono-Regular.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationMono-Regular.ttf",
    ],
    True: [
        "/usr/share/fonts/truetype/dejavu/DejaVuSansMono-Bold.ttf",
        "/usr/share/fonts/truetype/liberation2/LiberationMono-Bold.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationMono-Bold.ttf",
    ],
}
PALETTE = {
    0: (139, 148, 158),
    1: (248, 113, 113),
    2: (74, 222, 128),
    3: (250, 204, 21),
    4: (96, 165, 250),
    5: (244, 114, 182),
    6: (56, 189, 248),
    7: (230, 237, 243),
    8: (125, 141, 166),
    9: (252, 165, 165),
    10: (134, 239, 172),
    11: (253, 230, 138),
    12: (147, 197, 253),
    13: (249, 168, 212),
    14: (103, 232, 249),
    15: (255, 255, 255),
}


def font_path(bold=False):
    for candidate in FONT_PATHS[bold]:
        if Path(candidate).is_file():
            return candidate
    raise SystemExit("no monospace font found")


def font(bold=False):
    return ImageFont.truetype(font_path(bold), FONT_SIZE)


def color_for(index):
    if index in PALETTE:
        return PALETTE[index]
    if 16 <= index <= 231:
        steps = (0, 95, 135, 175, 215, 255)
        value = index - 16
        return (steps[value // 36], steps[(value // 6) % 6], steps[value % 6])
    if 232 <= index <= 255:
        level = 8 + (index - 232) * 10
        return (level, level, level)
    return PALETTE[7]


PATH_PATTERN = r"/(?:home|var|opt|usr|srv|mnt|media|root|tmp)/[^\s|;]+"


def scrub(text):
    text = text.replace("\r", "")
    text = re.sub(PATH_PATTERN, lambda match: Path(match.group(0)).name, text)
    user = os.environ.get("USER", "")
    if user and user not in ("root", "user") and len(user) > 2:
        text = re.sub(rf"(?<![A-Za-z0-9_]){re.escape(user)}(?![A-Za-z0-9_])", "user", text)
    return text


def scrub_spans(text):
    spans = [(match.start(), match.end(), Path(match.group(0)).name) for match in re.finditer(PATH_PATTERN, text)]
    user = os.environ.get("USER", "")
    if user and user not in ("root", "user") and len(user) > 2:
        pattern = rf"(?<![A-Za-z0-9_]){re.escape(user)}(?![A-Za-z0-9_])"
        spans.extend((match.start(), match.end(), "user") for match in re.finditer(pattern, text))
    spans.sort()
    chosen = []
    end = -1
    for start, stop, replacement in spans:
        if start < end:
            continue
        chosen.append((start, stop, replacement))
        end = stop
    return chosen


class Screen:
    def __init__(self, rows=ROWS, cols=COLS):
        self.rows = rows
        self.cols = cols
        self.cells = [[(" ", 7, False, False) for _ in range(cols)] for _ in range(rows)]
        self.r = 0
        self.c = 0
        self.fg = 7
        self.bg = 0
        self.bold = False
        self.underline = False
        self.pending = ""

    def snapshot(self):
        return tuple(tuple(cell for cell in row) for row in self.cells)

    def put(self, char):
        if 0 <= self.r < self.rows and 0 <= self.c < self.cols:
            self.cells[self.r][self.c] = (char, self.fg, self.bold, self.underline)
        self.c += 1
        if self.c >= self.cols:
            self.c = 0
            self.r = min(self.rows - 1, self.r + 1)

    def erase(self, mode, line=False):
        blank = (" ", 7, False, False)
        if line:
            if mode == 2:
                for col in range(self.cols):
                    self.cells[self.r][col] = blank
            elif mode == 0:
                for col in range(self.c, self.cols):
                    self.cells[self.r][col] = blank
            elif mode == 1:
                for col in range(0, min(self.c + 1, self.cols)):
                    self.cells[self.r][col] = blank
            return
        if mode == 2 or mode == 3:
            self.cells = [[blank for _ in range(self.cols)] for _ in range(self.rows)]
            self.r = 0
            self.c = 0
        elif mode == 0:
            for col in range(self.c, self.cols):
                self.cells[self.r][col] = blank
            for row in range(self.r + 1, self.rows):
                self.cells[row] = [blank for _ in range(self.cols)]
        elif mode == 1:
            for row in range(self.r):
                self.cells[row] = [blank for _ in range(self.cols)]
            for col in range(0, min(self.c + 1, self.cols)):
                self.cells[self.r][col] = blank

    def sgr(self, params):
        values = [int(item) if item.isdigit() else 0 for item in params.split(";")]
        index = 0
        while index < len(values):
            value = values[index]
            if value == 0:
                self.fg = 7
                self.bg = 0
                self.bold = False
                self.underline = False
            elif value == 1:
                self.bold = True
            elif value == 4:
                self.underline = True
            elif value in (21, 22):
                self.bold = False
            elif value == 24:
                self.underline = False
            elif value == 38 and index + 2 < len(values) and values[index + 1] == 5:
                self.fg = values[index + 2]
                index += 2
            elif value == 48 and index + 2 < len(values) and values[index + 1] == 5:
                self.bg = values[index + 2]
                index += 2
            elif 30 <= value <= 37:
                self.fg = value - 30
            elif 40 <= value <= 47:
                self.bg = value - 40
            elif 90 <= value <= 97:
                self.fg = value - 90 + 8
            elif 100 <= value <= 107:
                self.bg = value - 100 + 8
            elif value == 39:
                self.fg = 7
            elif value == 49:
                self.bg = 0
            index += 1

    def csi(self, params, command):
        if command == "m":
            self.sgr(params)
            return
        if params.startswith("?"):
            return
        values = [int(item) for item in params.split(";") if item.isdigit()]
        first = values[0] if values else 0
        if command in ("H", "f"):
            self.r = max(0, (values[0] if values else 1) - 1)
            self.c = max(0, (values[1] if len(values) > 1 else 1) - 1)
        elif command == "A":
            self.r = max(0, self.r - (first or 1))
        elif command == "B":
            self.r = min(self.rows - 1, self.r + (first or 1))
        elif command == "C":
            self.c = min(self.cols - 1, self.c + (first or 1))
        elif command == "D":
            self.c = max(0, self.c - (first or 1))
        elif command == "E":
            self.r = min(self.rows - 1, self.r + (first or 1))
            self.c = 0
        elif command == "F":
            self.r = max(0, self.r - (first or 1))
            self.c = 0
        elif command == "G":
            self.c = max(0, (first or 1) - 1)
        elif command == "J":
            self.erase(first)
        elif command == "K":
            self.erase(first, line=True)

    def feed(self, text):
        if self.pending:
            text = self.pending + text
            self.pending = ""
        index = 0
        while index < len(text):
            char = text[index]
            if char == "\x1b":
                if index + 1 >= len(text):
                    self.pending = text[index:]
                    return
                following = text[index + 1]
                if following == "[":
                    end = index + 2
                    while end < len(text) and not ("@" <= text[end] <= "~"):
                        end += 1
                    if end >= len(text):
                        self.pending = text[index:]
                        return
                    self.csi(text[index + 2:end], text[end])
                    index = end + 1
                elif following == "]":
                    end = index + 2
                    while end < len(text) and text[end] not in "\x07\x1b":
                        end += 1
                    if end >= len(text):
                        self.pending = text[index:]
                        return
                    if text[end] == "\x1b":
                        if end + 1 >= len(text):
                            self.pending = text[index:]
                            return
                        end += 2 if text[end + 1] == "\\" else 1
                    else:
                        end += 1
                    index = end
                else:
                    index += 2
            elif char == "\r":
                self.c = 0
                index += 1
            elif char == "\n":
                self.r = min(self.rows - 1, self.r + 1)
                index += 1
            elif char == "\b":
                self.c = max(0, self.c - 1)
                index += 1
            else:
                self.put(char)
                index += 1


def scrub_snapshot(snapshot):
    cleaned_rows = []
    for row in snapshot:
        cells = [list(cell) for cell in row]
        text = "".join(cell[0] for cell in row)
        for start, stop, replacement in scrub_spans(text):
            stop = min(stop, len(cells))
            for offset in range(start, stop):
                index = offset - start
                cells[offset][0] = replacement[index] if index < len(replacement) else " "
        cleaned_rows.append(tuple(tuple(cell) for cell in cells))
    return tuple(cleaned_rows)


def set_winsize(fd, rows, cols):
    fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))


def spawn(binary, args, env):
    master, slave = pty.openpty()
    set_winsize(slave, ROWS, COLS)
    pid = os.fork()
    if pid == 0:
        try:
            os.close(master)
            os.setsid()
            try:
                fcntl.ioctl(slave, termios.TIOCSCTTY, 0)
            except OSError:
                pass
            os.dup2(slave, 0)
            os.dup2(slave, 1)
            os.dup2(slave, 2)
            if slave > 2:
                os.close(slave)
            os.execve(str(binary), [str(binary)] + list(args), env)
        except BaseException:
            os._exit(127)
    os.close(slave)
    return pid, master


def read_all(pid, master, timeout):
    chunks = []
    deadline = time.monotonic() + timeout
    while True:
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            try:
                os.kill(pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            break
        ready, _, _ = select.select([master], [], [], min(0.1, remaining))
        if not ready:
            continue
        try:
            data = os.read(master, 65536)
        except OSError:
            break
        if not data:
            break
        chunks.append(data)
    os.close(master)
    try:
        os.waitpid(pid, 0)
    except ChildProcessError:
        pass
    return b"".join(chunks)


def capture_cli(binary, args, env):
    raw = read_all(*spawn(binary, args, env), timeout=15)
    text = raw.decode("utf-8", "replace").replace("\r\n", "\n").replace("\r", "\n")
    return scrub(text).rstrip("\n")


def capture_tui(binary, env, home):
    marker = home / ".local/share/lightguard/tui_onboarded"
    marker.parent.mkdir(parents=True, exist_ok=True)
    marker.write_text("1")
    pid, master = spawn(binary, ["tui"], env)
    events = []
    start = time.monotonic()
    sent = False
    while time.monotonic() - start < TUI_SECONDS + 1.0:
        now = time.monotonic() - start
        ready, _, _ = select.select([master], [], [], 0.05)
        if ready:
            try:
                data = os.read(master, 65536)
            except OSError:
                break
            if not data:
                break
            events.append((time.monotonic() - start, data))
        if not sent and now >= TUI_SECONDS - 1.0:
            os.write(master, b"q")
            sent = True
        if sent and now >= TUI_SECONDS - 0.1:
            break
    try:
        os.close(master)
    except OSError:
        pass
    try:
        done, _ = os.waitpid(pid, os.WNOHANG)
        if done == 0:
            os.kill(pid, signal.SIGTERM)
            os.waitpid(pid, 0)
    except (ChildProcessError, ProcessLookupError):
        pass
    return events


def replay_tui(events):
    screen = Screen()
    decoder = codecs.getincrementaldecoder("utf-8")("replace")
    frames = []
    index = 0
    for frame_index in range(round(TUI_SECONDS * FPS)):
        target = frame_index / FPS
        while index < len(events) and events[index][0] <= target:
            screen.feed(decoder.decode(events[index][1]))
            index += 1
        frames.append(scrub_snapshot(screen.snapshot()))
    while index < len(events):
        screen.feed(decoder.decode(events[index][1]))
        index += 1
    screen.feed(decoder.decode(b"", final=True))
    return frames, scrub_snapshot(screen.snapshot())


def render_frame(snapshot, title):
    regular = font(False)
    bold = font(True)
    width = PAD * 2 + COLS * CELL_W
    height = PAD * 2 + TITLE_H + ROWS * CELL_H
    image = Image.new("RGB", (width, height), "#050810")
    draw = ImageDraw.Draw(image)
    draw.rounded_rectangle((4, 7, width - 4, height - 3), radius=18, fill="#050810")
    draw.rounded_rectangle((0, 0, width - 5, height - 7), radius=18, fill="#111827", outline="#1f2a3d", width=2)
    draw.line((PAD, PAD + TITLE_H - 1, width - PAD, PAD + TITLE_H - 1), fill="#1f2a3d", width=1)
    for offset, color in ((0, "#f87171"), (18, "#fbbf24"), (36, "#34d399")):
        draw.ellipse((PAD + 12 + offset, PAD + 15, PAD + 21 + offset, PAD + 24), fill=color)
    title_font = ImageFont.truetype(font_path(True), 14)
    draw.text((PAD + 72, PAD + 11), title, font=title_font, fill="#93a4bd")
    term_x = PAD
    term_y = PAD + TITLE_H
    draw.rectangle(
        (term_x, term_y, term_x + COLS * CELL_W, term_y + ROWS * CELL_H),
        fill="#0b1220",
        outline="#263449",
        width=1,
    )
    for row_index, row in enumerate(snapshot):
        row_y = term_y + row_index * CELL_H + 1
        for column in range(min(COLS, len(row))):
            char, fg, is_bold, underline = row[column]
            if char == " ":
                continue
            chosen = bold if is_bold else regular
            color = color_for(fg)
            x = term_x + column * CELL_W
            draw.text((x, row_y), char, font=chosen, fill=color)
            if underline:
                draw.line((x, row_y + CELL_H - 2, x + CELL_W, row_y + CELL_H - 2), fill=color)
    return image


def add_segment(screen, frames, args, output, count):
    prefix = "$ " + " ".join(["lightguard"] + list(args))
    typed = []
    for char in prefix:
        screen.feed(char)
        typed.append(scrub_snapshot(screen.snapshot()))
    if len(typed) > count:
        positions = [round(index * (len(typed) - 1) / max(1, count - 1)) for index in range(count)]
        sampled = [typed[position] for position in positions]
        frames.extend(sampled)
        return
    frames.extend(typed)
    remaining = count - len(typed)
    screen.feed("\n")
    rendered = []
    for line in output.splitlines():
        screen.feed(line + "\n")
        rendered.append(scrub_snapshot(screen.snapshot()))
    if not rendered:
        rendered = [scrub_snapshot(screen.snapshot())]
    base = max(1, remaining // len(rendered))
    for index, frame in enumerate(rendered):
        frames.extend([frame] * (base if index < len(rendered) - 1 else remaining - base * (len(rendered) - 1)))
    screen.feed("\n")


def add_tui_intro(screen, frames):
    prefix = "$ lightguard tui"
    typed = []
    for char in prefix:
        screen.feed(char)
        typed.append(scrub_snapshot(screen.snapshot()))
    count = FPS
    positions = [round(index * (len(typed) - 1) / max(1, count - 1)) for index in range(count)]
    frames.extend(typed[position] for position in positions)


def encode_gif(frames, destination, title):
    width = PAD * 2 + COLS * CELL_W
    height = PAD * 2 + TITLE_H + ROWS * CELL_H
    command = [
        "ffmpeg",
        "-hide_banner",
        "-loglevel",
        "error",
        "-y",
        "-f",
        "rawvideo",
        "-pix_fmt",
        "rgb24",
        "-s",
        f"{width}x{height}",
        "-r",
        str(FPS),
        "-i",
        "-",
        "-filter_complex",
        "[0:v]split[a][b];[a]palettegen=max_colors=64:stats_mode=diff[p];[b][p]paletteuse=dither=bayer:bayer_scale=2:diff_mode=rectangle[v]",
        "-map",
        "[v]",
        "-loop",
        "0",
        str(destination),
    ]
    process = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
    for frame in frames:
        process.stdin.write(render_frame(frame, title).tobytes())
    process.stdin.close()
    errors = process.stderr.read().decode("utf-8", "replace")
    status = process.wait()
    if status:
        raise SystemExit(f"ffmpeg failed: {errors.strip()}")


def isolated_env(home):
    runtime = home / ".runtime"
    runtime.mkdir(mode=0o700, exist_ok=True)
    return dict(
        os.environ,
        HOME=str(home),
        XDG_CONFIG_HOME=str(home / ".config"),
        XDG_DATA_HOME=str(home / ".local/share"),
        XDG_CACHE_HOME=str(home / ".cache"),
        XDG_RUNTIME_DIR=str(runtime),
        TMPDIR=str(home / "tmp"),
        TERM="xterm-256color",
        LANG="C.UTF-8",
        LC_ALL="C.UTF-8",
        COLUMNS=str(COLS),
        LINES=str(ROWS),
        PS1="$ ",
    )


def main():
    parser = argparse.ArgumentParser(description="Capture real Lightguard output into demo assets")
    parser.add_argument("--binary", default=str(ROOT / "target/release/lightguard"))
    args = parser.parse_args()
    binary = Path(args.binary).expanduser().resolve()
    if not binary.is_file() or not os.access(binary, os.X_OK):
        raise SystemExit(f"binary is not executable: {binary}")
    ASSETS.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="lightguard-demo-") as temporary:
        home = Path(temporary)
        (home / "tmp").mkdir(mode=0o700, exist_ok=True)
        env = isolated_env(home)
        captured = [
            (["--version"], capture_cli(binary, ["--version"], env)),
            (["status"], capture_cli(binary, ["status"], env)),
            (["top", "6"], capture_cli(binary, ["top", "6"], env)),
            (["whatif", "brave"], capture_cli(binary, ["whatif", "brave"], env)),
        ]
        tui_events = capture_tui(binary, env, home)
        tui_frames, hero_snapshot = replay_tui(tui_events)
    hero_text = "".join(cell[0] for row in hero_snapshot for cell in row)
    if "LIGHTGUARD" not in hero_text or "FIRST RUN" in hero_text:
        raise SystemExit("unexpected TUI capture")
    if any(not entry[1] for entry in captured):
        raise SystemExit("empty CLI capture")
    hero_path = ASSETS / "hero.png"
    gif_path = ASSETS / "demo.gif"
    render_frame(hero_snapshot, "lightguard / tui (captured)").save(hero_path, optimize=True)
    screen = Screen()
    frames = []
    add_segment(screen, frames, captured[0][0], captured[0][1], FPS * 3)
    add_segment(screen, frames, captured[1][0], captured[1][1], FPS * 6)
    add_segment(screen, frames, captured[2][0], captured[2][1], FPS * 6)
    add_segment(screen, frames, captured[3][0], captured[3][1], FPS * 5)
    add_tui_intro(screen, frames)
    frames.extend(tui_frames)
    frames.extend([tui_frames[-1]] * (round(TOTAL_SECONDS * FPS) - len(frames)))
    if len(frames) != round(TOTAL_SECONDS * FPS):
        raise SystemExit(f"unexpected frame count: {len(frames)}")
    for frame in frames:
        frame_text = "".join(cell[0] for row in frame for cell in row)
        if "\ufffd" in frame_text or "\x1b" in frame_text or re.search(r"\d+H", frame_text):
            raise SystemExit("garbled TUI frame: leaked escape sequence or broken UTF-8")
    encode_gif(frames, gif_path, "lightguard / read-only walkthrough")
    logo_root = ET.parse(ASSETS / "logo.svg").getroot()
    with Image.open(hero_path) as image:
        hero_info = f"{image.format} {image.size[0]}x{image.size[1]} mode={image.mode}"
    with Image.open(gif_path) as image:
        frame_count = image.n_frames
        durations = []
        for index in range(frame_count):
            image.seek(index)
            durations.append(image.info.get("duration", 0))
        gif_info = (
            f"{image.format} {image.size[0]}x{image.size[1]} mode={image.mode} "
            f"frames={frame_count} duration_ms={sum(durations)}"
        )
    print(f"Logo: SVG viewBox={logo_root.attrib.get('viewBox')}")
    print(f"Hero: {hero_path.relative_to(ROOT)} {hero_info} bytes={hero_path.stat().st_size}")
    print(f"Demo: {gif_path.relative_to(ROOT)} {gif_info} bytes={gif_path.stat().st_size}")
    print("Captured snippets:")
    for argv, output in captured:
        print("$ " + " ".join(["lightguard"] + argv))
        print(output)
        print()
    print("Validation:")
    print(f"  PIL hero: {hero_info}")
    print(f"  PIL demo: {gif_info}")


if __name__ == "__main__":
    main()
