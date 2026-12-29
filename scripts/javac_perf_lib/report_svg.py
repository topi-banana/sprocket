from __future__ import annotations

import math
import xml.sax.saxutils
from typing import Any

PANELS = (
    ("wall_time_ms", "Wall time", "ms"),
    ("cpu_time_ms", "CPU time", "ms"),
    ("max_rss_bytes", "Peak RSS", "bytes"),
    ("instructions", "CPU instructions", "count"),
    ("allocations", "Allocations", "count"),
    ("allocation_bytes", "Allocated bytes", "bytes"),
    ("io_bytes", "I/O bytes", "bytes"),
    ("minor_page_faults", "Minor page faults", "count"),
)


def nice_axis_max(max_value: float) -> float:
    if max_value <= 0:
        return 1.0
    exponent = math.floor(math.log10(max_value))
    base = 10.0**exponent
    fraction = max_value / base
    for limit in (1.0, 2.0, 2.5, 5.0, 10.0):
        if fraction <= limit:
            return limit * base
    return 10.0 * base


def format_metric_value(key: str, value: Any, *, axis: bool = False) -> str:
    if value is None:
        return "n/a"
    number = float(value)
    if key in ("wall_time_ms", "cpu_time_ms"):
        if number >= 1000.0:
            return f"{number / 1000.0:.2f} s"
        if axis:
            return f"{number:g} ms"
        return f"{number:.2f} ms"
    if key in ("max_rss_bytes", "allocation_bytes", "io_bytes"):
        units = ("B", "KiB", "MiB", "GiB", "TiB")
        scaled = number
        unit = units[0]
        for candidate in units:
            unit = candidate
            if abs(scaled) < 1024.0 or candidate == units[-1]:
                break
            scaled /= 1024.0
        if axis:
            return f"{scaled:g} {unit}"
        return f"{scaled:.2f} {unit}" if unit != "B" else f"{scaled:.0f} B"
    if abs(number) >= 1_000_000_000:
        return f"{number / 1_000_000_000:.2f}B" if not axis else f"{number / 1_000_000_000:g}B"
    if abs(number) >= 1_000_000:
        return f"{number / 1_000_000:.2f}M" if not axis else f"{number / 1_000_000:g}M"
    if abs(number) >= 1_000:
        return f"{number / 1_000:.2f}K" if not axis else f"{number / 1_000:g}K"
    if float(number).is_integer():
        return f"{int(number):,}"
    return f"{number:.2f}"


def _metric_value(entry: dict[str, Any], compiler: str, key: str) -> float | None:
    metrics = entry.get(compiler)
    if not isinstance(metrics, dict):
        return None
    value = metrics.get(key)
    if value is None:
        return None
    try:
        return float(value)
    except (TypeError, ValueError):
        return None


def _ratio_text(entry: dict[str, Any], key: str) -> str | None:
    ratios = entry.get("ratios")
    if isinstance(ratios, dict):
        ratio = ratios.get(key)
        if ratio is not None:
            try:
                return f"{float(ratio):.3f}x"
            except (TypeError, ValueError):
                pass
    sprocket = _metric_value(entry, "sprocket", key)
    openjdk = _metric_value(entry, "openjdk", key)
    if sprocket is not None and openjdk not in (None, 0.0):
        return f"{sprocket / openjdk:.3f}x"
    return None


def render_svg(entries: list[dict[str, Any]]) -> str:
    width = 960
    margin = 24
    columns = 2
    rows = (len(PANELS) + columns - 1) // columns
    top = 88
    panel_height = 168
    row_gap = 18
    column_gap = 24
    bottom = 38
    panel_width = (width - 2 * margin - (columns - 1) * column_gap) / columns
    height = top + rows * panel_height + (rows - 1) * row_gap + bottom

    blue = "#0969da"
    green = "#1a7f37"
    muted = "#57606a"
    border = "#d0d7de"
    text = "#1f2328"
    plot_background = "#f6f8fa"

    def coordinate(value: float) -> str:
        return f"{value:.2f}"

    lines = [
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height:.0f}" '
        f'viewBox="0 0 {width} {height:.0f}" role="img" aria-labelledby="title desc">',
        '<title id="title">sprocket-javac performance compared with OpenJDK javac</title>',
        '<desc id="desc">Small-multiple line charts of wall time, CPU time, peak RSS, '
        "CPU instructions, allocations, allocated bytes, I/O bytes, and page faults for "
        "sprocket-javac and OpenJDK javac over recorded runs.</desc>",
        '<rect width="100%" height="100%" fill="#ffffff"/>',
        '<g font-family="-apple-system, BlinkMacSystemFont, Segoe UI, Helvetica, Arial, sans-serif">',
        f'<text x="{margin}" y="34" font-size="19" font-weight="600" fill="{text}">'
        "sprocket-javac performance vs. OpenJDK javac</text>",
        f'<text x="{margin}" y="56" font-size="12" fill="{muted}">'
        "OpenJDK javac corpus workload &#183; lower is better &#183; panel title shows "
        "latest sprocket/OpenJDK ratio</text>",
    ]

    legend_y = 56
    lines.append(
        f'<line x1="{width - 300}" y1="{legend_y - 4}" x2="{width - 278}" y2="{legend_y - 4}" '
        f'stroke="{blue}" stroke-width="2.5"/>'
        f'<circle cx="{width - 289}" cy="{legend_y - 4}" r="3.5" fill="{blue}"/>'
        f'<text x="{width - 270}" y="{legend_y}" font-size="12" fill="{text}">sprocket-javac</text>'
    )
    lines.append(
        f'<line x1="{width - 156}" y1="{legend_y - 4}" x2="{width - 134}" y2="{legend_y - 4}" '
        f'stroke="{green}" stroke-width="2.5" stroke-dasharray="5 3"/>'
        f'<circle cx="{width - 145}" cy="{legend_y - 4}" r="3.5" fill="{green}"/>'
        f'<text x="{width - 126}" y="{legend_y}" font-size="12" fill="{text}">OpenJDK javac</text>'
    )

    if not entries:
        lines.append(
            f'<text x="{width / 2}" y="{top + (height - top - bottom) / 2}" font-size="13" '
            f'text-anchor="middle" fill="{muted}">No performance history yet</text>'
        )
        lines.extend(["</g>", "</svg>"])
        return "\n".join(lines) + "\n"

    date_indices: list[int] = []
    count = len(entries)
    if count == 1:
        date_indices = [0]
    else:
        stride = max(1, (count + 4) // 5)
        date_indices = sorted(set(list(range(0, count, stride)) + [count - 1]))

    for panel_index, (key, title, _unit) in enumerate(PANELS):
        row = panel_index // columns
        column = panel_index % columns
        panel_x = margin + column * (panel_width + column_gap)
        panel_y = top + row * (panel_height + row_gap)
        plot_left = panel_x + 66
        plot_right = panel_x + panel_width - 10
        plot_top = panel_y + 26
        plot_bottom = panel_y + panel_height - 18
        plot_width = plot_right - plot_left
        plot_height = plot_bottom - plot_top

        sprocket_values = [
            _metric_value(entry, "sprocket", key) for entry in entries
        ]
        openjdk_values = [_metric_value(entry, "openjdk", key) for entry in entries]
        numeric_values = [
            value
            for value in sprocket_values + openjdk_values
            if value is not None and value >= 0
        ]
        y_max = nice_axis_max(max(numeric_values + [0.0]))

        def x_position(index: int) -> float:
            if count == 1:
                return plot_left + plot_width / 2
            return plot_left + plot_width * index / (count - 1)

        def y_position(value: float) -> float:
            return plot_bottom - plot_height * min(max(value, 0.0), y_max) / y_max

        lines.append(
            f'<rect x="{coordinate(panel_x)}" y="{coordinate(panel_y)}" '
            f'width="{coordinate(panel_width)}" height="{coordinate(panel_height)}" '
            f'rx="6" fill="{plot_background}" stroke="{border}" stroke-width="1"/>'
        )
        lines.append(
            f'<text x="{coordinate(panel_x + 10)}" y="{coordinate(panel_y + 17)}" '
            f'font-size="13" font-weight="600" fill="{text}">'
            f'{xml.sax.saxutils.escape(title)}</text>'
        )
        latest_ratio = _ratio_text(entries[-1], key)
        if latest_ratio is not None:
            lines.append(
                f'<text x="{coordinate(panel_x + panel_width - 10)}" '
                f'y="{coordinate(panel_y + 17)}" font-size="11" font-weight="600" '
                f'text-anchor="end" fill="{blue}">{xml.sax.saxutils.escape(latest_ratio)}</text>'
            )

        ticks = 3
        for tick in range(ticks + 1):
            value = y_max * tick / ticks
            y = y_position(value)
            lines.append(
                f'<line x1="{coordinate(plot_left)}" y1="{coordinate(y)}" '
                f'x2="{coordinate(plot_right)}" y2="{coordinate(y)}" '
                f'stroke="{border}" stroke-width="1"'
                + (' stroke-dasharray="3 4"' if tick else "")
                + "/>"
            )
            label = format_metric_value(key, value, axis=True)
            lines.append(
                f'<text x="{coordinate(plot_left - 6)}" y="{coordinate(y + 4)}" '
                f'font-size="10" text-anchor="end" fill="{muted}">'
                f'{xml.sax.saxutils.escape(label)}</text>'
            )
        lines.append(
            f'<line x1="{coordinate(plot_left)}" y1="{coordinate(plot_top)}" '
            f'x2="{coordinate(plot_left)}" y2="{coordinate(plot_bottom)}" '
            f'stroke="{muted}" stroke-width="1"/>'
            f'<line x1="{coordinate(plot_left)}" y1="{coordinate(plot_bottom)}" '
            f'x2="{coordinate(plot_right)}" y2="{coordinate(plot_bottom)}" '
            f'stroke="{muted}" stroke-width="1"/>'
        )

        sprocket_points = [
            (x_position(index), y_position(value))
            if value is not None
            else None
            for index, value in enumerate(sprocket_values)
        ]
        openjdk_points = [
            (x_position(index), y_position(value))
            if value is not None
            else None
            for index, value in enumerate(openjdk_values)
        ]
        if count > 1:
            if all(point is not None for point in openjdk_points):
                lines.append(
                    f'<polyline fill="none" stroke="{green}" stroke-width="2" '
                    'stroke-dasharray="5 3" points="'
                    + " ".join(f"{coordinate(x)},{coordinate(y)}" for x, y in openjdk_points if y is not None)
                    + '"/>'
                )
            if all(point is not None for point in sprocket_points):
                lines.append(
                    f'<polyline fill="none" stroke="{blue}" stroke-width="2" points="'
                    + " ".join(f"{coordinate(x)},{coordinate(y)}" for x, y in sprocket_points if y is not None)
                    + '"/>'
                )

        for index, entry in enumerate(entries):
            sprocket_value = sprocket_values[index]
            openjdk_value = openjdk_values[index]
            ratio = _ratio_text(entry, key)
            tooltip = (
                f"{entry.get('recorded_at', '')} · commit "
                f"{str(entry.get('commit', ''))[:8]}"
                f"{' (dirty)' if entry.get('dirty') else ''} · {title}: "
                f"sprocket {format_metric_value(key, sprocket_value)} vs "
                f"OpenJDK {format_metric_value(key, openjdk_value)}"
                + (f" ({ratio})" if ratio else "")
            )
            lines.append(f"<g><title>{xml.sax.saxutils.escape(tooltip)}</title>")
            if openjdk_points[index] is not None:
                x, y = openjdk_points[index]
                lines.append(
                    f'<circle cx="{coordinate(x)}" cy="{coordinate(y)}" r="3" '
                    f'fill="{green}" stroke="#ffffff" stroke-width="1"/>'
                )
            if sprocket_points[index] is not None:
                x, y = sprocket_points[index]
                lines.append(
                    f'<circle cx="{coordinate(x)}" cy="{coordinate(y)}" r="3" '
                    f'fill="{blue}" stroke="#ffffff" stroke-width="1"/>'
                )
            lines.append("</g>")

        if row == rows - 1:
            for index in date_indices:
                date = str(entries[index].get("recorded_at", ""))[:10]
                x = x_position(index)
                if count == 1:
                    anchor = "middle"
                else:
                    anchor = (
                        "start"
                        if index == 0
                        else "end"
                        if index == count - 1
                        else "middle"
                    )
                lines.append(
                    f'<text x="{coordinate(x)}" y="{coordinate(panel_y + panel_height - 4)}" '
                    f'font-size="9" text-anchor="{anchor}" fill="{muted}">'
                    f'{xml.sax.saxutils.escape(date)}</text>'
                )

    lines.append(
        f'<text x="{width / 2}" y="{height - 10}" font-size="11" '
        f'text-anchor="middle" fill="{muted}">Recorded runs (newest at right)</text>'
    )
    lines.append("</g>")
    lines.append("</svg>")
    return "\n".join(lines) + "\n"
