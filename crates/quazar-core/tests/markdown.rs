use quazar_core::{
    excerpt, extract_wikilinks, plain_text, render_markdown_preview, rewrite_wikilinks,
};

#[test]
fn extract_wikilinks_handles_aliases_duplicates_and_code() {
    let body = "\
[[Alpha]] and [[Beta|alias]] and [[Alpha]] and [[ Gamma ]]
`[[InlineCode]]`

```md
[[FencedCode]]
```

~~~
[[TildeFence]]
~~~

![[Embed.png]]
![[Embed2.png|alt]]
[[Delta|with | pipe]]
";
    let links = extract_wikilinks(body);
    assert_eq!(links, vec!["Alpha", "Beta", "Gamma", "Delta"]);
    assert!(extract_wikilinks("no links here").is_empty());
    // Unclosed or empty links are ignored.
    assert!(extract_wikilinks("[[ ]] [[unclosed").is_empty());
}

#[test]
fn rewrite_wikilinks_preserves_alias_and_code() {
    let body = "\
[[Alpha]] [[alpha|Alias]] [[Alpha| spaced ]] [[Other]] [[Alphabet]] [[ Alpha ]]
inline `[[Alpha]]` and ![[Alpha]]

```
[[Alpha]]
```
";
    let rewritten = rewrite_wikilinks(body, "Alpha", "Omega");
    assert_eq!(
        rewritten,
        "\
[[Omega]] [[Omega|Alias]] [[Omega| spaced ]] [[Other]] [[Alphabet]] [[Omega]]
inline `[[Alpha]]` and ![[Alpha]]

```
[[Alpha]]
```
"
    );
    // Non-matching or identical rename is a no-op.
    assert_eq!(rewrite_wikilinks(body, "Nope", "X"), body);
    assert_eq!(rewrite_wikilinks(body, "Alpha", "Alpha"), body);
    // Special characters in titles survive rewriting.
    let special = rewrite_wikilinks("[[Old]]", "Old", "New & Shiny");
    assert_eq!(special, "[[New & Shiny]]");
}

#[test]
fn plain_text_and_excerpt_strip_markup() {
    let markdown = "\
# Title

**Bold** and *em* with [link text](https://example.com/secret) and `code`.

- [x] done item
- [ ] open item

<div>hidden block</div>

Inline <b>html</b> here.
";
    let text = plain_text(markdown);
    assert!(text.contains("Title"));
    assert!(text.contains("Bold and em with link text and code."));
    assert!(text.contains("[x] done item"));
    assert!(text.contains("[ ] open item"));
    assert!(text.contains("Inline html here."));
    assert!(!text.contains("https://example.com"));
    assert!(!text.contains('*'));
    assert!(!text.contains('<'));
    assert!(!text.contains("hidden block"));

    assert_eq!(excerpt("Short **text**", 50), "Short text");
    assert_eq!(excerpt("", 10), "");
    assert_eq!(excerpt("anything", 0), "");
    let long = "word ".repeat(60);
    let cut = excerpt(&long, 40);
    assert!(cut.chars().count() <= 40);
    assert!(cut.ends_with('…'));
    assert!(!cut.ends_with(" …"));
}

#[test]
fn preview_escapes_raw_html_and_blocks_external_images() {
    let markdown = "\
Hello <script>alert('x')</script> world

<div onclick=\"evil()\">block</div>

![alt text](https://evil.example/track.png)

![data image](data:image/png;base64,AAAA)

![local pic](images/pic.png)
";
    let html = render_markdown_preview(markdown);
    assert!(!html.contains("<script"));
    assert!(!html.contains("<div"));
    assert!(html.contains("&lt;script&gt;"));
    assert!(html.contains("&lt;div"));
    // External and data images never produce <img> or leak their URLs.
    assert!(!html.contains("evil.example"));
    assert!(!html.contains("data:image"));
    assert!(html.contains("alt text"));
    assert!(html.contains("data image"));
    // Safe relative images are allowed.
    assert!(html.contains("<img src=\"images/pic.png\" alt=\"local pic\" loading=\"lazy\">"));
    assert_eq!(html.matches("<img").count(), 1);
}

#[test]
fn preview_link_sanitization_allowlist() {
    let markdown = "\
[web](https://example.com/a?b=1&c=2)
[mail](mailto:user@example.com)
[local](notes/page.md)
[frag](#heading)
[js](javascript:alert(1))
[data](data:text/html,<script>)
[file](file:///etc/passwd)
[proto](//evil.example/x)
[up](../../etc/passwd)
";
    let html = render_markdown_preview(markdown);
    assert!(html.contains("href=\"https://example.com/a?b=1&amp;c=2\""));
    assert!(html.contains("href=\"mailto:user@example.com\""));
    assert!(html.contains("href=\"notes/page.md\""));
    assert!(html.contains("href=\"#heading\""));
    assert!(!html.contains("javascript:"));
    assert!(!html.contains("data:text"));
    assert!(!html.contains("file:///"));
    assert!(!html.contains("//evil.example"));
    assert!(!html.contains("../../etc/passwd"));
    assert!(html.contains("<span class=\"link-disabled\">js</span>"));
    assert!(html.contains("<span class=\"link-disabled\">file</span>"));
}

#[test]
fn preview_wikilinks_and_embeds_become_quazar_links() {
    let markdown = "\
See [[Rust]] and [[Black Holes|the void]] and [[Alpha Beta|alias & more]].

![[pic.png|Preview]]

Inline `[[InlineFake]]` and:

```md
[[FencedFake]]
```

[[Café]]
";
    let html = render_markdown_preview(markdown);
    assert!(html.contains("<a href=\"quazar://doc/Rust\">Rust</a>"));
    assert!(html.contains("<a href=\"quazar://doc/Black%20Holes\">the void</a>"));
    assert!(html.contains("<a href=\"quazar://doc/Alpha%20Beta\">alias &amp; more</a>"));
    assert!(html.contains("<a href=\"quazar://attachment/pic.png\">Preview</a>"));
    assert!(html.contains("<a href=\"quazar://doc/Caf%C3%A9\">Café</a>"));
    // Code spans/outputs are not converted into links.
    assert!(!html.contains("quazar://doc/InlineFake"));
    assert!(!html.contains("quazar://doc/FencedFake"));
    assert!(html.contains("[[InlineFake]]"));
    assert!(html.contains("[[FencedFake]]"));
    assert!(!html.contains("<img"));
}

#[test]
fn preview_renders_markdown_constructs_safely() {
    let markdown = "\
# Heading

**bold** *em* ~~strike~~

- [x] done
- [ ] todo

| Name | Value |
| --- | --- |
| A | 1 |

```rust
fn main() { let s = \"<tag>\"; }
```

> quote

---
";
    let html = render_markdown_preview(markdown);
    assert!(html.contains("<h1>Heading</h1>"));
    assert!(html.contains("<strong>bold</strong>"));
    assert!(html.contains("<em>em</em>"));
    assert!(html.contains("<del>strike</del>"));
    assert!(html.contains("type=\"checkbox\" disabled checked"));
    assert!(html.contains("type=\"checkbox\" disabled>"));
    assert!(html.contains("<table>"));
    assert!(html.contains("<th>Name</th>"));
    assert!(html.contains("<td>A</td>"));
    assert!(html.contains("<pre><code class=\"language-rust\">"));
    assert!(html.contains("&lt;tag&gt;"));
    assert!(!html.contains("<tag>"));
    assert!(html.contains("<blockquote>"));
    assert!(html.contains("<hr>"));
}

#[test]
fn preview_rejects_control_characters_in_destinations() {
    // ASCII tab/newline/control characters inside destinations must never be
    // trimmed or squeezed into an executable scheme like "javascript:".
    let markdown = "\
[tab](<java\tscript:alert(1)>)

[entity](java&#9;script:alert(1))

[ctrl](<http://example.com/\u{0001}path>)

[unicode](<http://example.com/\u{0085}path>)

![tab image](<java\tscript:alert(1)>)

![entity image](java&#9;script:alert(1))

![ctrl image](<pic\u{0007}.png>)

[safe](https://example.com/ok)
";
    let html = render_markdown_preview(markdown);
    assert!(
        !html.to_ascii_lowercase().contains("script:"),
        "control chars leaked a script scheme: {html}"
    );
    assert!(!html.contains("<img"), "unsafe image emitted: {html}");
    assert!(html.contains("<span class=\"link-disabled\">tab</span>"));
    assert!(html.contains("<span class=\"link-disabled\">ctrl</span>"));
    assert!(html.contains("<span class=\"link-disabled\">unicode</span>"));
    assert!(html.contains("<span class=\"image-alt\">tab image</span>"));
    assert!(html.contains("href=\"https://example.com/ok\""));
    // No href may contain the hostile destinations.
    for attr in html.split("href=\"").skip(1) {
        let value = attr.split('"').next().unwrap_or("");
        assert!(!value.contains("java"), "bad href: {value}");
        assert!(!value.chars().any(char::is_control));
    }
}
