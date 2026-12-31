import QtQuick
import QtQuick.Controls as QQC2
import org.kde.kirigami as Kirigami
import org.kde.kcmutils as KCM

KCM.SimpleKCM {
    property alias cfg_showDpi: showDpi.checked
    property bool cfg_showDpiDefault: false

    Kirigami.FormLayout {
        QQC2.CheckBox {
            id: showDpi
            text: Qt.locale().name.startsWith("vi") ? "Hiện DPI cạnh mức pin" : "Show the DPI beside the battery"
        }
    }
}
