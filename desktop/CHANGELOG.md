# Kuro pro počítač – co je nového

Při vydání nové verze sem přidej sekci `## X.Y.Z` (stejné číslo jako v `Cargo.toml`).
Workflow ji vloží na začátek vydání na GitHubu a aplikace ji ukáže u nalezené aktualizace.
Bez sekce pro vydávanou verzi build selže.

## 0.1.7

- Ovládání hlasitosti v přehrávači: posuvník a ikona reproduktoru (ztlumit), šipky nahoru/dolů a kolečko myši mění hlasitost, `M` ztlumí. Hlasitost se pamatuje.
- Opraveno: po přepnutí titulků nebo zvukové stopy se výběr v nabídce hned ukáže správně.
- Zdroje, které jsou jen trailer pouštěný dokola, jsou v seznamu až na konci s upozorněním.
- U převodů z Přehraj.to a Hellspy se ukazuje jen jazyk zvuku, který v souboru opravdu je.

## 0.1.6

- Synchronizace s telefonem a s dalšími počítači ve stejné Wi-Fi: spárování QR kódem, pak se samy přenášejí oblíbené, rozkoukané a nastavení zobrazeného obsahu.
- Když se na obou zařízeních koukalo na totéž, zůstane to, co je dál.
- Přihlášení k Webshare přes spárovaný telefon nebo počítač.
- Kurzor se v přehrávači schová spolu s ovládáním.

## 0.1.5

- macOS: přehrávač mpv je přímo v aplikaci. Odpadá instalace přes MacPorts nebo Homebrew i potřeba Xcode, takže Kuro jde nainstalovat i na starší Macy s macOS 11 a 12 (Intel i Apple Silicon).

## 0.1.4

- Záložky Filmy, Seriály a Anime jako na Androidu. Ukážou se jen druhy zapnuté v nastavení.
- Nová Knihovna s rozkoukanými a oblíbenými. Oblíbené jsou i na domovské stránce.
- Nastavení je pod ozubeným kolečkem vpravo nahoře.
- Jen jedno okno: když Kuro spustíš znovu, ukáže se to už otevřené.
- Kuro si pamatuje velikost, pozici a maximalizaci okna.
- Opraveno zarovnání horní lišty a názvu v přehrávači.

## 0.1.3

- Instalátor pro Windows: zástupce na ploše a v nabídce Start, odinstalace v Nastavení → Aplikace.
- Ikona Kuro přímo v programu.
- Aktualizace z aplikace na Windows nainstaluje novou verzi sama a Kuro znovu spustí.

## 0.1.2

- Opraven pád při spuštění na Linuxu se starší knihovnou mpv (Ubuntu 22.04).

## 0.1.1

- První vydání pro Windows, Linux a macOS.
- Instalace jedním příkazem, ruční aktualizace v nastavení.
