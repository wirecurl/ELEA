pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import Elea

// The detail of a photo, its sharpness and noise, its vignette and its grain.
ColumnLayout {
    id: root

    required property PhotoEditor editor
    // Whether grain can be changed.
    required property bool grained
    // The same for sharpness and noise.
    required property bool refining
    // Whether one of those is held.
    readonly property bool held: sharpness.held || noise.held || colorNoise.held
    readonly property var settings: [
        { value: EditAmount.Setting.Texture, label: qsTr("Texture") },
        { value: EditAmount.Setting.Clarity, label: qsTr("Clarity") },
        { value: EditAmount.Setting.Dehaze, label: qsTr("Dehaze") }
    ]

    // One of sharpness and noise is another one.
    signal refined()

    spacing: 6
    onVisibleChanged: if (visible) root.editor.expectDetail()

    // A setting whose shape is behind an icon.
    component Shaped: ColumnLayout {
        id: shaped

        required property int setting
        required property string label
        required property string buttonName
        required property string tip
        required property var shape
        readonly property bool held: main.held || shaped.shapeHeld > 0
        // How many parts of its shape are held.
        property int shapeHeld: 0

        signal moved()

        Layout.fillWidth: true
        spacing: root.spacing

        AmountSlider {
            id: main
            objectName: "amount" + setting
            Layout.fillWidth: true
            editor: root.editor
            setting: shaped.setting
            label: shaped.label
            onMoved: shaped.moved()
            beside: IconButton {
                id: shapeButton
                objectName: shaped.buttonName
                implicitHeight: 32
                leftPadding: 7
                rightPadding: 7
                checkable: true
                iconName: "sliders"
                tip: shaped.tip
                fill: checked ? Theme.controlPressed : "transparent"
                Accessible.expandable: true
                Accessible.expanded: checked
            }
        }
        EditAmount {
            id: strength
            editor: root.editor
            setting: shaped.setting
        }
        Repeater {
            model: shaped.shape

            AmountSlider {
                required property var modelData
                objectName: "amount" + modelData.value
                Layout.fillWidth: true
                visible: shapeButton.checked
                // At 0 there is no shape to see.
                enabled: strength.value !== 0
                editor: root.editor
                setting: modelData.value
                label: modelData.label
                step: modelData.step ?? 1
                onMoved: shaped.moved()
                onHeldChanged: shaped.shapeHeld += held ? 1 : -1
            }
        }
    }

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
    Shaped {
        id: sharpness
        visible: root.refining
        setting: EditAmount.Setting.Sharpness
        label: qsTr("Sharpness")
        buttonName: "sharpnessShape"
        tip: qsTr("Radius and protection of the sharpness")
        shape: [
            { value: EditAmount.Setting.SharpnessRadius, label: qsTr("Radius"), step: 0.1 },
            { value: EditAmount.Setting.SharpnessProtection, label: qsTr("Protect smooth") }
        ]
        onMoved: root.refined()
    }
    AmountSlider {
        id: noise
        objectName: "amount" + setting
        Layout.fillWidth: true
        visible: root.refining
        editor: root.editor
        setting: EditAmount.Setting.Noise
        label: qsTr("Denoise")
        onMoved: root.refined()
    }
    AmountSlider {
        id: colorNoise
        objectName: "amount" + setting
        Layout.fillWidth: true
        visible: root.refining
        editor: root.editor
        setting: EditAmount.Setting.ColorNoise
        label: qsTr("Colour noise")
        onMoved: root.refined()
    }
    Shaped {
        setting: EditAmount.Setting.Vignette
        label: qsTr("Vignette")
        buttonName: "vignetteShape"
        tip: qsTr("Shape of the vignette")
        shape: [
            { value: EditAmount.Setting.VignetteMidpoint, label: qsTr("Midpoint") },
            { value: EditAmount.Setting.VignetteFeather, label: qsTr("Feather") },
            { value: EditAmount.Setting.VignetteRoundness, label: qsTr("Roundness") }
        ]
    }
    Shaped {
        visible: root.grained
        setting: EditAmount.Setting.Grain
        label: qsTr("Grain")
        buttonName: "grainShape"
        tip: qsTr("Size and roughness of the grain")
        shape: [
            { value: EditAmount.Setting.GrainSize, label: qsTr("Size") },
            { value: EditAmount.Setting.GrainRoughness, label: qsTr("Roughness") }
        ]
    }
}
