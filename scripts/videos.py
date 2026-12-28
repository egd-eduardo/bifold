#!/usr/bin/env python3
"""Put the addresses of the tutorial videos where they belong.

engine/core/help/videos.json is the source: per language the YouTube address of
the overview ("quick") and of the detailed video ("full"), and the second at
which each topic of the help begins. This writes the table in README.md and
docs/tutorial.md and the data of docs/index.html. Run it after changing it.
"""
import json
import pathlib
import re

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

page = ROOT / "docs/index.html"
text, n = re.subn(r"(?m)^const DATA = .*;$", lambda _: "const DATA = " + json.dumps(data, ensure_ascii=False).replace("</", "<\\/") + ";", page.read_text("utf-8"))
assert n == 1
page.write_text(text, "utf-8")
table = "<!-- videos: written by scripts/videos.py -->\n| Language | 1 minute | Everything, with chapters |\n| --- | --- | --- |\n" + "\n".join(rows) + "\n<!-- /videos -->"
for f in ("README.md", "docs/tutorial.md"):
    text, n = re.subn(r"<!-- videos:.*?<!-- /videos -->", lambda _: table, (ROOT / f).read_text("utf-8"), flags=re.S)
    assert n == 1, f
    (ROOT / f).write_text(text, "utf-8")
print(len(rows), "languages")
