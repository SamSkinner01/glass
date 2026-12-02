from message import Response, reason


def render(response: Response, method: str) -> str:
    """The response as HTTP/1.1 text, lines separated by "\\n": the status line "HTTP/1.1 STATUS REASON",
    the headers plus `content-length` (the body's length in UTF-8 bytes) as "name: value", sorted by
    name, an empty line, and the body. For a HEAD request the body is left out, but `content-length`
    still gives its length."""
    headers = dict(response.headers)
    headers["content-length"] = str(len(response.body.encode("utf-8")))
    lines = [f"HTTP/1.1 {response.status} {reason(response.status)}"]
    for name in sorted(headers):
        lines.append(f"{name}: {headers[name]}")
    lines.append("")
    body = "" if method == "HEAD" else response.body
    return "\n".join(lines) + "\n" + body
