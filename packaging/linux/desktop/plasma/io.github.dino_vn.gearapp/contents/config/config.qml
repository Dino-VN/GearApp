import org.kde.plasma.configuration

ConfigModel {
    ConfigCategory {
        name: Qt.locale().name.startsWith("vi") ? "Chung" : "General"
        icon: "gearapp"
        source: "ConfigGeneral.qml"
    }
}
