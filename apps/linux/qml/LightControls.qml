pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import Elea

// The light of a photo.
ColumnLayout {
    id: root

    required property PhotoEditor editor
    readonly property var settings: [
        { value: EditAmount.Setting.Exposure, label: qsTr("Exposure"), step: 0.05 },
        { value: EditAmount.Setting.Contrast, label: qsTr("Contrast"), step: 1 },
        { value: EditAmount.Setting.Highlights, label: qsTr("Highlights"), step: 1 },
        { value: EditAmount.Setting.Shadows, label: qsTr("Shadows"), step: 1 },
        { value: EditAmount.Setting.Whites, label: qsTr("Whites"), step: 1 },
        { value: EditAmount.Setting.Blacks, label: qsTr("Blacks"), step: 1 },
        { value: EditAmount.Setting.EvenLight, label: qsTr("Even light"), step: 1 }
    ]

    spacing: 6

    Repeater {
        model: root.settings

        AmountSlider {
            required property var modelData
            objectName: "amount" + modelData.value
            Layout.fillWidth: true
            editor: root.editor
            setting: modelData.value
            label: modelData.label
            step: modelData.step
        }
    }
    ToneCurve {
        objectName: "toneCurve"
        Layout.fillWidth: true
        Layout.topMargin: 8
        editor: root.editor
    }
}
