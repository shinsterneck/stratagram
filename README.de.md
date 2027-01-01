# Stratagram

[English](README.md) · [简体中文](README.zh-CN.md) · Deutsch · [日本語](README.ja.md)

[![Build](https://github.com/shinsterneck/stratagram/actions/workflows/build.yml/badge.svg)](https://github.com/shinsterneck/stratagram/actions/workflows/build.yml)

Ein Editor für Netzwerkdiagramme, mit dem du ein Netzwerk in wenigen Minuten auf den Bildschirm
bringst. Einheitliche Symbole und Linientypen übernehmen die Gestaltung, damit du dich auf die
Topologie konzentrieren kannst und alle in deinem Team das Ergebnis gleich lesen.

**[stratagram.app](https://stratagram.app)** · **[Im Browser ausprobieren](https://stratagram.app/editor/)** · **[Dokumentation](https://github.com/shinsterneck/stratagram/wiki)**

![Stratagram](site/shots/desktop-app.png)

- Gerätetypen mit eigenen Formen und Linientypen, die zeigen, was eine Verbindung überträgt
  (802.1Q, L2, L3, IPsec, VXLAN, MPLS und mehr)
- Geräte in Stapeln hinzufügen, zwischen Ports ziehen, um sie zu verbinden, und die Topologie mit
  dem automatischen Layout anordnen
- Frontansichten mit nummerierten Ports und Verkabelung, die sich durch Patchfelder hindurch von
  Ende zu Ende verfolgen lässt
- Ebenen, Blätter, Rahmen mit Schriftfeld sowie helle, dunkle und Neon-Designs
- Export als SVG, PNG, draw.io und Cisco Modeling Labs; einfache JSON-Dateien

Stratagram läuft als Desktop-App unter Linux und Windows, im Browser und als Plugin in NetBox, das
jeden Standort aus den Daten von NetBox zeichnet. Der Editor unterstützt Englisch, vereinfachtes
Chinesisch, Deutsch und Japanisch. Die Sprache wählst du in der Werkzeugleiste im Browser oder in
der Statusleiste der Desktop-App. Deine Wahl bleibt für den nächsten Besuch gespeichert.

Der Web-, der NetBox- und der Desktop-Editor teilen sich die Sprachkataloge für Englisch,
vereinfachtes Chinesisch, Deutsch und Japanisch in `web/www/locales/`. Der Code der Oberfläche
verweist auf feste Schlüssel wie `file.save`. Bearbeite die passenden Einträge in `en.js` und
optional in `zh-CN.js`, `de.js` und `ja.js`. Fehlende Übersetzungen fallen auf Englisch zurück.
Behalte benannte Platzhalter wie `{name}` in allen Übersetzungen bei. Mit
`node --test web/tests/locales.test.mjs` prüfst du die Kataloge. `core-messages.js` ordnet die
Meldungen des Rust-Controllers diesen Schlüsseln zu. Beschriftungen, die Rust erzeugt,
Voreinstellungen neuer Dokumente und Meldungen der Kommandozeile nutzen die Kataloge in
`core/locales/`. Exporte verwenden die Sprache des Editors. Exporte und Layout auf der
Kommandozeile verwenden standardmäßig Englisch. Mit `--lang de` wählst du Deutsch, mit
`--lang ja` Japanisch, mit `--lang zh-CN` Chinesisch und mit `--lang en` Englisch. Diagnosemeldungen
richten sich nach `LC_ALL`, `LC_MESSAGES` oder `LANG` in dieser Reihenfolge, danach nach der
Spracheinstellung des Systems. Ein Sprachwechsel lässt Namen und Texte, die schon im Diagramm
stehen, unverändert.

![Stratagram in NetBox](site/shots/netbox-editor.png)

## Installation

- **Windows:** das Installationsprogramm aus dem [neuesten Release](https://github.com/shinsterneck/stratagram/releases/latest)
- **Arch Linux:** `yay -S stratagram-bin` (oder `stratagram`, um aus dem Quellcode zu bauen)
- **Andere Linux-Systeme:** der Linux-Download aus dem [neuesten Release](https://github.com/shinsterneck/stratagram/releases/latest) oder aus dem Quellcode bauen
- **Browser:** <https://stratagram.app/editor/>, installierbar als App, die auch offline funktioniert
- **NetBox 4.5 bis 4.7:** `pip install netbox-stratagram`

Das [Wiki](https://github.com/shinsterneck/stratagram/wiki) beschreibt die
[Installation](https://github.com/shinsterneck/stratagram/wiki/Installation), das
[Bauen aus dem Quellcode](https://github.com/shinsterneck/stratagram/wiki/Building-from-source),
die Bedienung des Editors, das Dateiformat und die Kommandozeile. Das Wiki ist auf Englisch.

## Lizenz

Copyright 2026 Shin Sterneck. Lizenziert unter der [Apache License, Version 2.0](LICENSE): Du darfst
Stratagram frei nutzen, ändern und weitergeben, auch kommerziell. Kopien und Builds, die du
weitergibst, ob geändert oder nicht, behalten die Lizenz und die Datei [NOTICE](NOTICE), die das
ursprüngliche Werk nennt.

Stratagram baut auf Open-Source-Bibliotheken mit eigenen Lizenzen auf (MIT, Apache-2.0, Zlib,
Unicode und andere): `cargo about generate -c about.toml about.hbs` listet sie mit ihren
Lizenztexten auf, und die Release-Downloads enthalten diese Liste als `THIRD-PARTY-LICENSES.txt`.
Die Desktop-App nutzt Qt unter der GNU LGPL v3, dynamisch gelinkt.

### Marken

Produkt- und Firmennamen wie Cisco, NetBox, Amazon Web Services (AWS), Microsoft Azure, Google
Cloud, Alibaba Cloud, Deutsche Telekom (Telekom Cloud), STACKIT, Zscaler und draw.io sind Marken
ihrer jeweiligen Inhaber. Stratagram verwendet sie nur, um die Produkte und Dienste zu benennen,
die ein Diagramm zeigt. Die Kacheln der Cloud-Anbieter sind einfache Platzhalter (ein Buchstabe oder
Kurzname in der Farbe des Anbieters), keine Logos der Anbieter, und das Router-Symbol ist eine
eigene Zeichnung von Stratagram im Stil gängiger Netzwerksymbole. Stratagram steht mit keinem von
ihnen in Verbindung und wird von keinem von ihnen unterstützt.
