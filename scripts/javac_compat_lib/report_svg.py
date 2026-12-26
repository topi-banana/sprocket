from __future__ import annotations

import xml.sax.saxutils
from typing import Any

from .common import percentage


def nice_axis_max(max_percentage: float) -> float:
    for limit in (1.0, 2.0, 5.0, 10.0, 20.0, 25.0, 50.0, 100.0):
        if max_percentage <= limit:
            return limit
    return 100.0



def render_svg(entries: list[dict[str, Any]]) -> str:
    width = 960
    height = 420
    left = 72
    right = 28
    top = 86
    bottom = 72
    plot_width = width - left - right
    plot_height = height - top - bottom
    plot_bottom = top + plot_height

    compatibility_series = [float(item.get("compatibility_rate", 0.0)) * 100.0 for item in entries]
    compile_series = [float(item.get("compile_rate", 0.0)) * 100.0 for item in entries]
    max_value = max(compatibility_series + compile_series + [0.0])
    y_max = nice_axis_max(max_value)

    def x_position(index: int) -> float:
        if len(entries) == 1:
            return left + plot_width / 2
        return left + plot_width * index / (len(entries) - 1)

    def y_position(value: float) -> float:
        return plot_bottom - plot_height * value / y_max

    def coordinate(value: float) -> str:
        return f"{value:.2f}"

    blue = "#0969da"
    green = "#1a7f37"
    muted = "#57606a"
    border = "#d0d7de"
    text = "#1f2328"

    lines = [
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" '
        f'viewBox="0 0 {width} {height}" role="img" aria-labelledby="title desc">',
        '<title id="title">sprocket-javac compatibility with OpenJDK javac</title>',
        '<desc id="desc">Line chart of byte-for-byte class file compatibility and compile '
        "success rates over recorded runs against the OpenJDK javac test corpus.</desc>",
        '<rect width="100%" height="100%" fill="#ffffff"/>',
        '<g font-family="-apple-system, BlinkMacSystemFont, Segoe UI, Helvetica, Arial, sans-serif">',
        f'<text x="{left}" y="34" font-size="19" font-weight="600" fill="{text}">'
        "sprocket-javac compatibility with OpenJDK javac</text>",
        f'<text x="{left}" y="56" font-size="12" fill="{muted}">'
        "OpenJDK test/langtools/tools/javac &#183; byte-for-byte class file parity"
        " vs. compile success</text>",
    ]

    # Legend
    legend_y = 56
    lines.append(
        f'<line x1="{width - 280}" y1="{legend_y - 4}" x2="{width - 258}" y2="{legend_y - 4}" '
        f'stroke="{blue}" stroke-width="2.5"/>'
        f'<circle cx="{width - 269}" cy="{legend_y - 4}" r="3.5" fill="{blue}"/>'
        f'<text x="{width - 250}" y="{legend_y}" font-size="12" fill="{text}">Byte-exact</text>'
    )
    lines.append(
        f'<line x1="{width - 160}" y1="{legend_y - 4}" x2="{width - 138}" y2="{legend_y - 4}" '
        f'stroke="{green}" stroke-width="2.5" stroke-dasharray="5 3"/>'
        f'<circle cx="{width - 149}" cy="{legend_y - 4}" r="3.5" fill="{green}"/>'
        f'<text x="{width - 130}" y="{legend_y}" font-size="12" fill="{text}">Compile success</text>'
    )

    # Horizontal grid and y-axis labels
    ticks = 4
    for tick in range(ticks + 1):
        value = y_max * tick / ticks
        y = y_position(value)
        lines.append(
            f'<line x1="{left}" y1="{coordinate(y)}" x2="{width - right}" y2="{coordinate(y)}" '
            f'stroke="{border}" stroke-width="1"'
            + (' stroke-dasharray="3 4"' if tick else "")
            + "/>"
        )
        label = f"{value:g}%"
        lines.append(
            f'<text x="{left - 10}" y="{coordinate(y + 4)}" font-size="11" '
            f'text-anchor="end" fill="{muted}">{label}</text>'
        )

    # Axis lines
    lines.append(
        f'<line x1="{left}" y1="{top}" x2="{left}" y2="{plot_bottom}" stroke="{muted}" stroke-width="1"/>'
        f'<line x1="{left}" y1="{plot_bottom}" x2="{width - right}" y2="{plot_bottom}" '
        f'stroke="{muted}" stroke-width="1"/>'
    )

    if entries:
        blue_points = [
            (x_position(index), y_position(value))
            for index, value in enumerate(compatibility_series)
        ]
        green_points = [
            (x_position(index), y_position(value))
            for index, value in enumerate(compile_series)
        ]
        if len(entries) > 1:
            lines.append(
                f'<polyline fill="none" stroke="{green}" stroke-width="2.5" '
                'stroke-dasharray="5 3" points="'
                + " ".join(f"{coordinate(x)},{coordinate(y)}" for x, y in green_points)
                + '"/>'
            )
            lines.append(
                f'<polyline fill="none" stroke="{blue}" stroke-width="2.5" points="'
                + " ".join(f"{coordinate(x)},{coordinate(y)}" for x, y in blue_points)
                + '"/>'
            )
        for index, item in enumerate(entries):
            x = x_position(index)
            compat_y = y_position(compatibility_series[index])
            compile_y = y_position(compile_series[index])
            tooltip = (
                f"{item.get('recorded_at', '')} · commit {str(item.get('commit', ''))[:8]}"
                f"{' (dirty)' if item.get('dirty') else ''} · "
                f"byte-exact {percentage(float(item.get('compatibility_rate', 0.0)))} "
                f"({item.get('compatible', 0)}/{item.get('reference_compiled', 0)}) · "
                f"compiled {percentage(float(item.get('compile_rate', 0.0)))} "
                f"({item.get('builtin_compiled', 0)}/{item.get('reference_compiled', 0)})"
            )
            tooltip_escaped = xml.sax.saxutils.escape(tooltip)
            lines.append(f'<g><title>{tooltip_escaped}</title>')
            lines.append(
                f'<circle cx="{coordinate(x)}" cy="{coordinate(compile_y)}" r="4" '
                f'fill="{green}" stroke="#ffffff" stroke-width="1.5"/>'
            )
            lines.append(
                f'<circle cx="{coordinate(x)}" cy="{coordinate(compat_y)}" r="4" '
                f'fill="{blue}" stroke="#ffffff" stroke-width="1.5"/>'
            )
            lines.append("</g>")

        # Annotate the latest point.
        last_x = x_position(len(entries) - 1)
        anchor = "end" if last_x > width - right - 100 else "start"
        dx = -8 if anchor == "end" else 8
        last_compat = compatibility_series[-1]
        last_compile = compile_series[-1]
        lines.append(
            f'<text x="{coordinate(last_x + dx)}" y="{coordinate(y_position(last_compat) - 8)}" '
            f'font-size="11" font-weight="600" text-anchor="{anchor}" fill="{blue}">'
            f"{percentage(last_compat / 100.0)}</text>"
        )
        lines.append(
            f'<text x="{coordinate(last_x + dx)}" y="{coordinate(y_position(last_compile) + 15)}" '
            f'font-size="11" font-weight="600" text-anchor="{anchor}" fill="{green}">'
            f"{percentage(last_compile / 100.0)}</text>"
        )

        # Sparse x-axis date labels.
        count = len(entries)
        if count == 1:
            indices = [0]
        else:
            stride = max(1, (count + 4) // 5)
            indices = sorted(set(list(range(0, count, stride)) + [count - 1]))
        for index in indices:
            date = str(entries[index].get("recorded_at", ""))[:10]
            x = x_position(index)
            if count == 1:
                anchor = "middle"
            else:
                anchor = "start" if index == 0 else "end" if index == count - 1 else "middle"
            lines.append(
                f'<text x="{coordinate(x)}" y="{height - 36}" font-size="11" '
                f'text-anchor="{anchor}" fill="{muted}">{xml.sax.saxutils.escape(date)}</text>'
            )
    else:
        lines.append(
            f'<text x="{left + plot_width / 2}" y="{top + plot_height / 2}" font-size="13" '
            f'text-anchor="middle" fill="{muted}">No compatibility history yet</text>'
        )

    lines.append(
        f'<text x="{left + plot_width / 2}" y="{height - 12}" font-size="11" '
        f'text-anchor="middle" fill="{muted}">Recorded runs (newest at right)</text>'
    )
    lines.append("</g>")
    lines.append("</svg>")
    return "\n".join(lines) + "\n"

