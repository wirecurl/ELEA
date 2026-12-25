pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import Elea

// The detail of a photo and its vignette.
ColumnLayout {
    id: root

    required property PhotoEditor editor
    readonly property var settings: [
        { value: EditAmount.Setting.Texture, label: qsTr("Texture") },
        { value: EditAmount.Setting.Clarity, label: qsTr("Clarity") },
        { value: EditAmount.Setting.Dehaze, label: qsTr("Dehaze") }
    ]
    readonly property var shape: [
        { value: EditAmount.Setting.VignetteMidpoint, label: qsTr("Midpoint") },
        { value: EditAmount.Setting.VignetteFeather, label: qsTr("Feather") },
        { value: EditAmount.Setting.VignetteRoundness, label: qsTr("Roundness") }
    ]

    spacing: 6
    onVisibleChanged: if (visible) root.editor.expectDetail()

    Repeater {
        model: root.settings

        AmountSlider {
            required property var modelData
            objectName: "amount" + modelData.value
            Layout.fillWidth: true
            editor: root.editor
            setting: modelData.value
            label: modelData.label
        }
    }
    AmountSlider {
        objectName: "amount" + setting
        Layout.fillWidth: true
        editor: root.editor
        setting: EditAmount.Setting.Vignette
        label: qsTr("Vignette")
        beside: IconButton {
            id: shapeButton
            objectName: "vignetteShape"
            implicitHeight: 32
            leftPadding: 7
            rightPadding: 7
            checkable: true
            iconName: "sliders"
            tip: qsTr("Shape of the vignette")
            fill: checked ? Theme.controlPressed : "transparent"
            Accessible.expandable: true
            Accessible.expanded: checked
        }
    }
    EditAmount {
        id: vignette
        editor: root.editor
        setting: EditAmount.Setting.Vignette
    }
    Repeater {
        model: root.shape

        AmountSlider {
            required property var modelData
            objectName: "amount" + modelData.value
            Layout.fillWidth: true
            visible: shapeButton.checked
            // Without a vignette there is no shape to see.
            enabled: vignette.value !== 0
            editor: root.editor
            setting: modelData.value
            label: modelData.label
        }
    }
}
