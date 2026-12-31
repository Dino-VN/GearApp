// The battery of each device on the panel of Plasma. A click shows the devices, scrolling changes the DPI level of the mouse.
// Plasma reads this where GearApp is installed, so it is replaced with every update of the app; see desktop/bar.sh.
import QtQuick
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.plasma.components as PlasmaComponents
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.plasma5support as Plasma5Support
import org.kde.plasma.plasmoid

PlasmoidItem {
    id: root

    readonly property string app: "\"${XDG_DATA_HOME:-$HOME/.local/share}/gearapp/app/gearapp\""
    property var status: ({ running: false, language: "", low: 15, devices: [] })
    readonly property bool vi: status.language ? status.language === "vi" : Qt.locale().name.startsWith("vi")
    readonly property var devices: status.running ? status.devices : []
    // What the panel shows, of those that were not hidden in the settings: a mouse on its cable has no battery, but its DPI.
    readonly property var shown: devices.filter(d => !d.hidden).map(d => ({ device: d, text: [
        d.battery !== null ? d.battery + "%" : "",
        d.dpi !== null && (d.battery === null || Plasmoid.configuration.showDpi) ? String(d.dpi) : ""
    ].filter(t => t).join(" · ") })).filter(s => s.text)

    function pick(vietnamese, english) { return vi ? vietnamese : english }
    function symbol(device) { return device.kind === "keyboard" ? "input-keyboard-symbolic" : "input-mouse-symbolic" }
    function paint(device) {
        if (device.charging) return Kirigami.Theme.positiveTextColor
        if (!device.online) return Kirigami.Theme.disabledTextColor
        return device.battery !== null && device.battery <= status.low ? Kirigami.Theme.negativeTextColor : Kirigami.Theme.textColor
    }
    function read(line) {
        try {
            const next = JSON.parse(line)
            if (Array.isArray(next.devices)) status = next
        } catch (e) {}
    }
    // The new state shows at once.
    function ask(words) { runner.connectSource(anew(app + " " + words + " && " + app + " --status")) }
    // The same command again, while the engine still has the last one, would only give the old output.
    property int runs: 0
    function anew(command) { return command + " #" + ++runs }
    function quote(text) { return "'" + text.replace(/'/g, "'\\''") + "'" }

    // A command here gives its output when it ends, so one waits for the next change and is started again.
    Plasma5Support.DataSource {
        id: follower
        engine: "executable"
        onNewData: (source, data) => {
            disconnectSource(source)
            root.read(data["stdout"])
            if (data["exit code"] === 0 && data["stdout"]) connectSource(root.anew(root.app + " --status --change"))
            else again.start()
        }
        Component.onCompleted: connectSource(root.anew(root.app + " --status"))
    }
    // GearApp does not run, or is just being updated.
    Timer { id: again; interval: 3000; onTriggered: follower.connectSource(root.anew(root.app + " --status")) }
    Plasma5Support.DataSource {
        id: runner
        engine: "executable"
        onNewData: (source, data) => {
            disconnectSource(source)
            root.read(data["stdout"])
        }
    }

    Plasmoid.icon: "gearapp"
    Plasmoid.status: shown.length > 0 ? PlasmaCore.Types.ActiveStatus : PlasmaCore.Types.PassiveStatus
    toolTipMainText: "GearApp"
    toolTipSubText: devices.length > 0 ? devices.map(d => d.name + " · " + d.detail).join("\n")
        : status.running ? pick("Không có thiết bị", "No devices") : pick("GearApp chưa chạy", "GearApp is not running")
    toolTipTextFormat: Text.PlainText

    compactRepresentation: MouseArea {
        id: compact
        readonly property bool vertical: Plasmoid.formFactor === PlasmaCore.Types.Vertical
        property int turned: 0

        Layout.minimumWidth: vertical ? 0 : line.implicitWidth
        Layout.minimumHeight: vertical ? line.implicitHeight : 0
        hoverEnabled: true
        onClicked: root.expanded = !root.expanded
        // A touchpad sends many small steps.
        onWheel: wheel => {
            turned += wheel.angleDelta.y
            if (Math.abs(turned) < 120 || dpiPause.running) return
            root.ask("--dpi " + (turned > 0 ? "next" : "prev"))
            turned = 0
            dpiPause.start()
        }
        Timer { id: dpiPause; interval: 150; onTriggered: compact.turned = 0 }

        GridLayout {
            id: line
            anchors.centerIn: parent
            flow: compact.vertical ? GridLayout.TopToBottom : GridLayout.LeftToRight
            rows: compact.vertical ? -1 : 1
            columns: compact.vertical ? 1 : -1
            rowSpacing: Kirigami.Units.smallSpacing
            columnSpacing: Kirigami.Units.smallSpacing

            Kirigami.Icon {
                visible: root.shown.length === 0
                source: "input-mouse-symbolic"
                color: Kirigami.Theme.disabledTextColor
                isMask: true
                Layout.preferredWidth: Kirigami.Units.iconSizes.small
                Layout.preferredHeight: Kirigami.Units.iconSizes.small
            }
            Repeater {
                model: root.shown
                GridLayout {
                    id: entry
                    required property var modelData
                    flow: line.flow
                    rows: line.rows
                    columns: line.columns
                    rowSpacing: 0
                    columnSpacing: Kirigami.Units.smallSpacing
                    Kirigami.Icon {
                        source: root.symbol(entry.modelData.device)
                        color: root.paint(entry.modelData.device)
                        isMask: true
                        Layout.alignment: Qt.AlignCenter
                        Layout.preferredWidth: Kirigami.Units.iconSizes.small
                        Layout.preferredHeight: Kirigami.Units.iconSizes.small
                    }
                    PlasmaComponents.Label {
                        text: entry.modelData.text
                        textFormat: Text.PlainText
                        color: root.paint(entry.modelData.device)
                        font: compact.vertical ? Kirigami.Theme.smallFont : Kirigami.Theme.defaultFont
                        Layout.alignment: Qt.AlignCenter
                    }
                }
            }
        }
    }

    fullRepresentation: ColumnLayout {
        Layout.minimumWidth: Kirigami.Units.gridUnit * 16
        Layout.preferredWidth: Kirigami.Units.gridUnit * 18
        Layout.minimumHeight: implicitHeight
        spacing: Kirigami.Units.largeSpacing

        PlasmaComponents.Label {
            visible: root.devices.length === 0
            text: root.toolTipSubText
            horizontalAlignment: Text.AlignHCenter
            Layout.fillWidth: true
            Layout.margins: Kirigami.Units.largeSpacing
        }
        Repeater {
            model: root.devices
            ColumnLayout {
                id: card
                required property var modelData
                spacing: Kirigami.Units.smallSpacing
                Layout.fillWidth: true
                Layout.fillHeight: false
                RowLayout {
                    spacing: Kirigami.Units.largeSpacing
                    Kirigami.Icon { source: root.symbol(card.modelData); Layout.preferredWidth: Kirigami.Units.iconSizes.medium; Layout.preferredHeight: Kirigami.Units.iconSizes.medium }
                    ColumnLayout {
                        spacing: 0
                        PlasmaComponents.Label { text: card.modelData.name; textFormat: Text.PlainText; elide: Text.ElideRight; font.bold: true; Layout.fillWidth: true }
                        PlasmaComponents.Label { text: card.modelData.detail; textFormat: Text.PlainText; elide: Text.ElideRight; opacity: 0.7; Layout.fillWidth: true }
                    }
                    PlasmaComponents.Label { visible: card.modelData.battery !== null; text: card.modelData.battery + "%"; color: root.paint(card.modelData) }
                }
                RowLayout {
                    visible: card.modelData.levels.length > 0
                    spacing: Kirigami.Units.smallSpacing
                    Repeater {
                        model: card.modelData.levels
                        PlasmaComponents.Button {
                            required property var modelData
                            required property int index
                            text: modelData
                            checkable: false
                            down: card.modelData.level === index + 1
                            enabled: card.modelData.online
                            Layout.fillWidth: true
                            onClicked: root.ask("--dpi " + modelData + " --device " + root.quote(card.modelData.name))
                        }
                    }
                }
            }
        }
        Item { Layout.fillHeight: true }
        PlasmaComponents.Button {
            text: root.pick("Mở GearApp", "Open GearApp")
            Layout.fillWidth: true
            // Without waiting for it: this may be the start of the app.
            onClicked: { runner.connectSource(root.anew("setsid -f " + root.app + " >/dev/null 2>&1")); root.expanded = false }
        }
    }
}
