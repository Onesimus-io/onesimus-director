# Onesimus File Daemon

`ofd` steuert Backup, Restore, Estimate und Verify. Die Verbindung zum
Director kann über gRPC laufen, ebenso seit P1 Stufe 3 die Datenverbindung zu
einem Onesimus Storage Daemon (osd, [osd.md](osd.md#transporte-grpc-und-bnet)).
Zu einem bareos-sd bleibt sie BNET. Die vorhandenen BNET-Wege bleiben **immer
als Fallback** erhalten.

## Verbindung und Fallback

```mermaid
flowchart LR
    D[odir] -->|zuerst: gRPC mit TLS| G[ofd gRPC-Port]
    D -->|Fallback: BNET mit TLS-PSK| B[ofd BNET-Port]
    G --> E[gemeinsame Job-Engine]
    B --> E
    E <-->|Daten zu osd: gRPC StorageDaemon/Data bzw. FileDaemon/Data| O[osd]
    E <-->|Daten zu bareos-sd und Fallback: BNET| S[Storage Daemon]
```

**Datenverbindung zu osd:** Laufen die Steuerverbindungen des Directors zu
ofd und zu osd beide über gRPC, hängt odir an `storage address=…` die
gRPC-Angaben des osd (`grpcport=… grpcname=… grpcca=…`); ofd ruft dann
`onesimus.stored.StorageDaemon/Data` an (aktiver Client) und fällt bei jedem
Fehler auf BNET zurück. Beim passiven Client (`Passive = yes`) ruft osd ofd
über `onesimus.filed.FileDaemon/Data` an; dieser RPC nimmt nur
`Hello Storage calling Start Job <Job>` an. Log-Zeilen: „Connected Storage
daemon at … over gRPC TLS|BNET“ bzw. „Storage daemon connects over gRPC
(passive client)“.

Bis 20.11.2026 fiel jeder Job-Worker des Directors still auf BNET zurück:
Der Worker schließt nach `fork()` die geerbten Deskriptoren, darunter die
Signal-Pipe von tokio, die jede gRPC-Laufzeit braucht („Bad file
descriptor“). Seitdem behält der Worker sie; Backup, Restore und Verify
laufen wirklich über gRPC (Beleg: Gerüst-Tests `tests/osd_grpc.rs`).

Für einen Client mit `Grpc Enable = yes` versucht der Director zuerst gRPC.
Scheitern Verbindung, Zertifikatsprüfung, Service-Aufruf oder gegenseitige
Anmeldung, protokolliert er die Ursache und versucht den bisherigen BNET-Pfad.
Auch alte Bareos File Daemons bleiben so erreichbar. Ohne die Option wird direkt
BNET verwendet. `TLS Enable` und `TLS Require` gelten weiterhin für den
BNET-Fallback; gRPC verwendet immer TLS mit Zertifikatsprüfung.

Der Fallback erfolgt **beim Verbindungsaufbau**. Ein bereits laufender Job wird
nach einem Verbindungsabbruch nicht über einen zweiten Transport wiederholt;
das könnte Dateizustände und Katalogeinträge doppelt verändern. Es gelten die
bestehenden Fehler- und Wiederholungsregeln des Jobs.

gRPC überträgt protobuf-Nachrichten mit getrennten Nutzdaten und Steuersignalen.
Die bestehende gegenseitige Hello-/CRAM-Anmeldung läuft innerhalb der TLS-
geschützten Sitzung. Die gemeinsame Job-Engine erhält lokal dieselben Nachrichten
wie bisher. Auch binäre Restore-Objekte behalten ihre Nachrichtengrenzen.
Monitor-Directors dürfen weiterhin nur die dafür freigegebenen Befehle nutzen.
Der Proto-Vertrag steht in [filed_service.proto](../../proto/filed_service.proto)
(`Control` für den Director, `Data` für osd beim passiven Client), der des
Storage Daemons in [stored_service.proto](../../proto/stored_service.proto).
Der Transport ist das Crate `onesimus-bnet-grpc`.

## File Daemon starten

Das Serverzertifikat muss für den DNS-Namen beziehungsweise die IP-Adresse des
File Daemons gültig sein. Der Director benötigt die ausstellende CA; bei einem
selbst signierten Zertifikat kann er dieses ausdrücklich als Vertrauensanker
verwenden. Schlüsseldatei und Konfiguration müssen für den Dienstbenutzer lesbar
sein.

```bash
ofd -f -c /etc/bareos/bareos-fd.d \
  --grpc-listen 0.0.0.0:10102 \
  --grpc-cert /etc/bareos/tls/filed.crt \
  --grpc-key /etc/bareos/tls/filed.key
```

Der bestehende BNET-Port aus der Client/FileDaemon-Ressource (normalerweise
`9102`) bleibt parallel offen. Passive Storage-Verbindungen nutzen weiterhin
diesen Port. Ohne `--grpc-listen` startet nur der bisherige BNET-Listener.
Die zusätzliche Adresse wird vor dem Start gebunden; Zertifikats- oder Bindfehler
führen zu einem Startfehler.

Die `Director`-Ressource im FD enthält wie bisher Name und Passwort des
berechtigten Directors. gRPC führt kein zweites Passwortsystem ein.

## Director konfigurieren

Die zusätzlichen Direktiven gehören in die **Client-Ressource des Onesimus
Directors**, nicht in eine Konfiguration des Original-Bareos-Directors:

```text
Client {
  Name = client-fd
  Address = client.example.org
  Port = 9102
  Password = "gemeinsames-passwort"
  Grpc Enable = yes
  Grpc Port = 10102
  Grpc CA Certificate File = /etc/bareos/tls/filed-ca.crt
  Grpc Server Name = client.example.org
}
```

| Direktive | Bedeutung |
| --- | --- |
| `Grpc Enable` | gRPC zuerst versuchen; Standard aus. BNET bleibt der Rückfall. |
| `Grpc Port` | gRPC-Port; Standard BNET-Port + `1000`. |
| `Grpc CA Certificate File` | PEM-Vertrauensanker für die Prüfung des FD-Serverzertifikats. Bei fehlender oder ungültiger Datei wird auf BNET zurückgefallen. |
| `Grpc Server Name` | Erwartete Zertifikatsidentität; Standard `Address`. |

Nach Änderungen die Director-Konfiguration neu laden. Neue Verbindungen nutzen
die neue Einstellung; bestehende Verbindungen werden nicht umgeschaltet.
Status, Resolve, SetDebug, Bandbreitensteuerung, Cancel, Estimate sowie die
Backup-/Restore-/Verify-Worker verwenden denselben gRPC-Versuch mit BNET-Fallback.

## Windows: Microsoft Defender

**Befund (gemessen am 28.11.2026):** Mit aktiver Echtzeitprüfung des
Microsoft Defender ist eine Sicherung vieler kleiner Dateien unter Windows um
ein Vielfaches langsamer. Engpass ist dann nicht ofd, nicht der Storage Daemon
und nicht der Director, sondern Defender, der jede Datei prüft, die ofd öffnet.

| Messung | Wert |
|---|---|
| Job | `WinD-Test` auf PDC: Laufwerk `D:` der Test-VM (Windows 11), 399 672 Dateien, 119 GB (Estimate), GZIP, VSS |
| Weg | `ofd.exe` (Release) auf der VM, passiver Client → osd auf der H340 (`H340File2`) → Katalog `PDC-18` |
| Durchsatz | Mittel 2,3–3,0 MB/s (nach GZIP), in Bäumen mit vielen kleinen Dateien (`rust`, `vcpkg`, `flutter`) bis herab auf 70 KB/s |
| Ergebnis | JobId 1816 `Backup OK` nach 2 h 40 min (13:37–16:18; hochgerechnet waren etwa 10 h, vermutlich lagen die langsamen Bäume mit vielen kleinen Dateien früh im Lauf): 403 209 Dateien, 122,4 GB gelesen, 28,8 GB geschrieben (GZIP 76,5 %), Mittel 3,0 MB/s, 0 Fehler, VSS ja, 2 Volumes |
| CPU in 5 s | `MsMpEng` (Defender) 1,47 s, `ofd` 0,23 s, `System` 0,14 s (8 Kerne) |
| Gegenseite | H340 zu 95 % untätig (osd 2 % CPU, kein E/A-Warten), PostgreSQL auf PDC untätig |

Der Durchsatz hängt damit an der Zahl der Dateien, nicht an den Bytes: jede
Datei kostet die Wartezeit der Defender-Prüfung (Öffnen, Sicherheitsinformation,
`BackupRead` aus der Schattenkopie). Ein Release-Build von ofd änderte daran
wenig (Debug-Build am Vortag 2,1 MB/s).

**Regel:** `ofd.exe` wird von der Echtzeitprüfung ausgenommen (Prozess-Ausnahme).
Das Windows-Setup setzt die Ausnahme **verpflichtend** (Entscheidung des
Maintainers vom 28.11.2026, umgesetzt im MSI des GUI-Repositorys, Commit
`201c0da`; auf der Windows-11-VM mit Tamper Protection geprüft):

- Feature `Ofd`, nicht abwählbar: `Add-MpPreference -ExclusionProcess "<BinDir>\ofd.exe"`,
  bei der Deinstallation `Remove-MpPreference -ExclusionProcess "<BinDir>\ofd.exe"`.
- In WiX eine Custom Action mit Administratorrechten (`Execute="deferred"`,
  `Impersonate="no"`) nach dem Kopieren der Dateien.
- Lässt sich die Ausnahme bei aktivem Defender nicht setzen (z. B. zentral
  verwaltet), bricht das Setup **nicht** ab (Entscheid des Maintainers), sondern
  schreibt eine Warnung ins MSI-Log und ins Ereignisprotokoll „Anwendung“; dann
  gilt die manuelle bzw. zentrale Einrichtung unten. Läuft ein anderer
  Virenschutz (Defender passiv), weist das Setup darauf hin, die Ausnahme dort
  einzurichten.
- Eine reine GUI-Installation (ohne Feature `Ofd`) setzt keine Ausnahme.
- Das Feature `Ofd` kommt ins MSI aus dem Windows-Zip dieses Repositorys:
  Der Workflow `package.yml` (Job `windows`, `scripts/windows/package-zip.ps1`)
  baut `onesimus-dird-<Version>-windows-x86_64.zip` mit `bin\ofd.exe` und
  `bin\oconsole.exe` und hängt es mit seiner `.sha256` bei einem Tag ans
  Release; URL und Hash gehören in `DIRD_WINDOWS_ZIP_URL` und
  `DIRD_WINDOWS_ZIP_SHA256` des GUI-Repositorys.

Für vorhandene Installationen oder ohne Setup (PowerShell als Administrator):

```powershell
Add-MpPreference -ExclusionProcess 'C:\Program Files\Onesimus\bin\ofd.exe'
Get-MpPreference | Select-Object -ExpandProperty ExclusionProcess
```

In verwalteten Umgebungen richtet die IT dieselbe Ausnahme zentral ein
(Gruppenrichtlinie, Intune/Defender for Endpoint).

**Signieren ersetzt die Ausnahme nicht.** Eine Authenticode-Signatur macht
`ofd.exe` vertrauenswürdig für SmartScreen und App-Steuerung (WDAC/AppLocker),
aber Defender prüft Dateiinhalte beim Zugriff unabhängig davon, welches
Programm sie liest. Es gibt keinen vorgesehenen Weg, mit dem sich ein Programm
selbst von der Prüfung ausnimmt. Signiert werden `ofd.exe` und das MSI
trotzdem, gegen Warnungen bei der Installation.

Stand der Windows-Portierung insgesamt: [PORTIERUNG-MACOS-WINDOWS.md](../plans/PORTIERUNG-MACOS-WINDOWS.md).

## Plugins

Die neue Plugin-Architektur verwendet signierte Rust-/WebAssembly-Komponenten
mit Capability-Freigaben. Ein Plugin benötigt einen passenden, vertrauenswürdigen
Signaturnachweis für genau sein Artefakt. Python und PyO3 gehören nicht zur neuen
Schnittstelle. Ein Original-Bareos-FD mit eigenen Python-Plugins bleibt als
externer BNET-Client unabhängig davon nutzbar.

Manifest, Trust Store und Host-Schnittstelle stehen unter
[Plugin-Architektur](plugin-architektur.md).

### Einrichtung

Jedes Plugin ist ein eigenes Debian-Paket je Architektur und legt sein
signiertes Bundle im Multiarch-Baum ab, z. B.
`/usr/lib/x86_64-linux-gnu/onesimus/plugins/<name>.pb`. Dieses Verzeichnis ist
die Vorgabe von `Plugin Directory`; es muss nur angegeben werden, wenn die
Bundles woanders liegen. Freigegeben wird ein Plugin in der Client-Ressource:

```
Client {
  Plugin Names = postgresql
  Plugin Policy = /etc/onesimus/plugin-policy.json
}
```

- `Plugin Names` ist eine Positivliste; ein installiertes, aber nicht genanntes
  Plugin läuft nicht.
- Ohne `Plugin Policy` läuft kein Plugin („Plugin … not found“ wie bisher).
  Die Vertrauensbasis (Root-CA, Generation, Widerrufsliste) ist in `ofd`
  einkompiliert (`ONESIMUS_PLUGIN_CA` beim Bauen); die Policy kann nur
  einschränken (`plugin_ids`, `allowed_capabilities`, zusätzliche Widerrufe,
  `valid_from`/`valid_until`) und darf `{}` sein. Eine fremde CA oder
  `signers` in der Policy sind ein Ladefehler. Ein `ofd` ohne eingebaute
  Vertrauensbasis lädt kein Plugin. Details:
  [Signier-Infrastruktur](../plans/SIGNIER-INFRASTRUKTUR.md).
- Jedes Bundle muss zur Suite-Version des `ofd` passen (Onesimus-Teil der
  Version, z. B. `0.2.0`); nach einem Update von `ofd` braucht es die Plugins
  desselben Releases.
- Policy, Plugin-Verzeichnis und Bundle müssen root gehören und dürfen für
  Gruppe und Andere nicht schreibbar sein, ebenso jedes Verzeichnis darüber.
  Sonst verweigert `ofd` das Plugin.
- Signatur, Policy und Widerruf werden bei jedem Job neu geprüft.

### Im FileSet

```
Include {
  Plugin = "postgresql:instance=main:databases=*"
}
```

Die Dateien eines Plugins erscheinen im Katalog unter ihrem virtuellen Pfad
(`/@postgresql/main/…`). Auf dem Volume steht die Plugin-Zeile mit maskierten
Passwörtern. Eine Schätzung (`estimate`) führt keine Plugins aus.

### Wiederherstellung

- **In Dateien (Vorgabe):** Mit `Where` schreibt `ofd` die Dateien unter
  `<Where>/@postgresql/…`, ohne Plugin-Code auszuführen. Das geht auch, wenn das
  Plugin fehlt, gesperrt oder abgelaufen ist.
- **Online:** Restore-Job mit Plugin Options `postgresql:restore_mode=online`
  (und gegebenenfalls Zugangsdaten); die Dateien gehen an das Plugin. Passwörter
  kommen nur aus dem Restore-Job, nie vom Volume.
- Ohne `Where` und ohne Online-Modus bricht der Restore ab, statt unter `/` zu
  schreiben.
