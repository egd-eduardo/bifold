#!/usr/bin/env python3
"""Put the addresses of the tutorial videos where they belong.

engine/core/help/videos.json is the source: per language the YouTube address of
the overview ("quick") and of the detailed video ("full"), and the second at
which each topic of the help begins. This writes the table in README.md and
docs/tutorial.md, and the pages for search engines and people in docs/ from
scripts/page.html and scripts/page.json. Run it after changing any of them.
"""
import html
import json
import pathlib
import re
from string import Template

ROOT = pathlib.Path(__file__).resolve().parent.parent
HELP = ROOT / "engine/core/help"
NAMES = {"en": "English", "de": "Deutsch", "es": "Español", "fr": "Français", "hi": "हिन्दी", "ja": "日本語", "lt": "Lietuvių", "pt": "Português", "uk": "Українська", "zh": "简体中文"}
# free file manager, overview, detailed, download, written guide, voice
WORDS = {
    "en": ["Free file manager for Mac, Windows and Linux", "Quick view", "Every part, step by step", "Download Bifold", "Written guide with all keys", "The voice is computer-generated. Pressing play loads the video from YouTube."],
    "de": ["Kostenloser Dateimanager für Mac, Windows und Linux", "Kurzer Überblick", "Alles, Schritt für Schritt", "Bifold herunterladen", "Schriftliche Anleitung mit allen Tasten (auf Englisch)", "Die Stimme ist computergeneriert. Beim Abspielen wird das Video von YouTube geladen."],
    "es": ["Gestor de archivos gratuito para Mac, Windows y Linux", "Vista rápida", "Todo, paso a paso", "Descargar Bifold", "Guía escrita con todas las teclas (en inglés)", "La voz está generada por ordenador. Al reproducirlo, el vídeo se carga desde YouTube."],
    "fr": ["Gestionnaire de fichiers gratuit pour Mac, Windows et Linux", "Aperçu rapide", "Tout, étape par étape", "Télécharger Bifold", "Guide écrit avec toutes les touches (en anglais)", "La voix est générée par ordinateur. La lecture charge la vidéo depuis YouTube."],
    "hi": ["Mac, Windows और Linux के लिए मुफ़्त फ़ाइल मैनेजर", "संक्षिप्त परिचय", "सब कुछ, कदम दर कदम", "Bifold डाउनलोड करें", "सभी कुंजियों वाली लिखित गाइड (अंग्रेज़ी में)", "यह आवाज़ कंप्यूटर से बनाई गई है। चलाने पर वीडियो YouTube से लोड होता है।"],
    "ja": ["Mac、Windows、Linux で使える無料のファイルマネージャー", "かんたん紹介", "すべてを、順を追って", "Bifold をダウンロード", "すべてのキーを載せたガイド（英語）", "音声はコンピューターで合成しています。再生すると YouTube から動画を読み込みます。"],
    "lt": ["Nemokama failų tvarkyklė „Mac“, „Windows“ ir „Linux“", "Trumpa apžvalga", "Viskas žingsnis po žingsnio", "Atsisiųsti „Bifold“", "Rašytinis vadovas su visais klavišais (anglų kalba)", "Balsas sukurtas kompiuteriu. Paleidus vaizdo įrašas įkeliamas iš „YouTube“."],
    "pt": ["Gestor de ficheiros gratuito para Mac, Windows e Linux", "Visão rápida", "Tudo, passo a passo", "Transferir o Bifold", "Guia escrito com todas as teclas (em inglês)", "A voz é gerada por computador. Ao reproduzir, o vídeo é carregado do YouTube."],
    "uk": ["Безкоштовний файловий менеджер для Mac, Windows і Linux", "Короткий огляд", "Усе, крок за кроком", "Завантажити Bifold", "Письмовий посібник з усіма клавішами (англійською)", "Голос створено комп’ютером. Після запуску відео завантажується з YouTube."],
    "zh": ["适用于 Mac、Windows 和 Linux 的免费文件管理器", "快速了解", "全部功能，分步讲解", "下载 Bifold", "包含所有按键的书面指南（英文）", "配音由计算机生成。播放时会从 YouTube 加载视频。"],
}

videos = json.loads((HELP / "videos.json").read_text("utf-8"))
data, rows = {}, []
for code, name in NAMES.items():
    v = videos.get(code)
    if not v:
        print("no videos in", name)
        continue
    assert all(re.fullmatch(r"[\w-]{11}", v[k]) for k in ("quick", "full")), code
    topics = json.loads((HELP / f"{code}.json").read_text("utf-8"))
    starts = [v["at"][t["id"]] for t in topics]
    assert starts == sorted(set(starts)) and starts[0] > 0, code
    data[code] = dict(name=name, **dict(zip(("sub", "quick", "full", "download", "guide", "note"), WORDS[code])), id={"quick": v["quick"], "full": v["full"]}, chapters=[[v["at"][t["id"]], t["title"]] for t in topics])
    rows.append(f"| {name} | [{WORDS[code][1]}](https://youtu.be/{v['quick']}) | [{WORDS[code][2]}](https://youtu.be/{v['full']}) |")

# The page: one for each language, whole without a script, so that search engines can read it.
SITE = "https://egd-eduardo.github.io/bifold/"
page, words, esc = Template((ROOT / "scripts/page.html").read_text("utf-8")), json.loads((ROOT / "scripts/page.json").read_text("utf-8")), html.escape
address = lambda code: SITE if code == "en" else f"{SITE}{code}/"
stamp = lambda s: f"{s // 60}:{s % 60:02}"
shot = (ROOT / "docs/images/panels-light.png").read_bytes()
for code, d in data.items():
    w, up = words[code], "" if code == "en" else "../"
    to = lambda c: up + ("" if c == "en" else c + "/") or "./"
    schema = {"@context": "https://schema.org", "@type": "SoftwareApplication", "name": "Bifold", "description": w["description"], "inLanguage": list(data), "applicationCategory": "UtilitiesApplication", "operatingSystem": "macOS 13+, Windows 10+, Linux", "offers": {"@type": "Offer", "price": "0", "priceCurrency": "USD"}, "isAccessibleForFree": True, "license": "https://www.apache.org/licenses/LICENSE-2.0", "url": address(code), "downloadUrl": "https://github.com/egd-eduardo/bifold/releases/latest", "screenshot": SITE + "images/panels-light.png", "image": SITE + "images/icon.png", "sameAs": "https://github.com/egd-eduardo/bifold", "featureList": [f[0] for f in w["facts"]]}
    text = page.substitute(
        {k: esc(w[k]) for k in ("title", "description", "lead", "what", "systems", "watch")}, **{k: esc(d[k]) for k in ("quick", "full", "download", "guide", "note")},
        code=code, up=up, site=SITE, address=address(code), home=json.dumps(code == "en"), codes=json.dumps(list(data)), quickid=d["id"]["quick"], fullid=d["id"]["full"],
        width=int.from_bytes(shot[16:20], "big"), height=int.from_bytes(shot[20:24], "big"), schema=json.dumps(schema, ensure_ascii=False).replace("</", "<\\/"),
        # Languages, not countries: whoever has another language gets English.
        alternates="\n".join(f'<link rel="alternate" hreflang="{h}" href="{address(c)}">' for h, c in [*((c, c) for c in data), ("x-default", "en")]),
        options="".join(f'<option value="{c}" data-to="{to(c)}">{x["name"]}</option>' for c, x in data.items()),
        languages="".join(f'<a href="{to(c)}" hreflang="{c}" lang="{c}">{x["name"]}</a>' for c, x in data.items()),
        facts="\n".join(f"<div><h3>{esc(a)}</h3><p>{esc(b)}</p></div>" for a, b in w["facts"]),
        chapters="\n".join(f'<li><a href="https://youtu.be/{d["id"]["full"]}?t={s}" data-at="{s}"><b>{stamp(s)}</b>{esc(t)}</a></li>' for s, t in d["chapters"]))
    f = ROOT / "docs" / up.replace("../", code) / "index.html"
    f.parent.mkdir(exist_ok=True)
    f.write_text(text, "utf-8")
(ROOT / "docs/sitemap.xml").write_text('<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n' + "".join(f"<url><loc>{address(c)}</loc></url>\n" for c in data) + "</urlset>\n", "utf-8")
table = "<!-- videos: written by scripts/videos.py -->\n| Language | 1 minute | Everything, with chapters |\n| --- | --- | --- |\n" + "\n".join(rows) + "\n<!-- /videos -->"
for f in ("README.md", "docs/tutorial.md"):
    text, n = re.subn(r"<!-- videos:.*?<!-- /videos -->", lambda _: table, (ROOT / f).read_text("utf-8"), flags=re.S)
    assert n == 1, f
    (ROOT / f).write_text(text, "utf-8")
print(len(rows), "languages")
