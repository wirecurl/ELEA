pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import Elea

// Turns, mirrors, straightens, tilts and cuts a photo to a ratio.
ColumnLayout {
    id: root

    required property PhotoEditor editor
    // Whether the perspective can be changed.
    required property bool tilting
    // Says something that shows on the photo only now and then.
    signal said(string text)

    readonly property var ratios: [
        { value: PhotoEditor.Ratio.Free, label: qsTr("Free") },
        { value: PhotoEditor.Ratio.Original, label: qsTr("Original") },
        { value: PhotoEditor.Ratio.Square, label: qsTr("Square") },
        { value: PhotoEditor.Ratio.FourToThree, label: "4:3" },
        { value: PhotoEditor.Ratio.ThreeToTwo, label: "3:2" },
        { value: PhotoEditor.Ratio.SixteenToNine, label: "16:9" }
    ]

    spacing: 22

    // Straightens and tilts the photo by the lines in it.
    function level(): void {
        const levelling = root.editor.level(root.tilting)
        if (levelling === PhotoEditor.Levelling.Level)
            root.said(qsTr("Already straight"))
        else if (levelling === PhotoEditor.Levelling.Unclear)
            root.said(qsTr("Found nothing to straighten"))
    }

    // Only tell how the keys of the editor are called.
    Shortcut { id: turnLeftKey; enabled: false; sequence: "Shift+R" }
    Shortcut { id: turnRightKey; enabled: false; sequence: "R" }
    Shortcut { id: mirrorKey; enabled: false; sequence: "M" }
    Shortcut { id: levelKey; enabled: false; sequence: "A" }

    component Heading: AppLabel {
        color: Theme.secondaryText
        font.pixelSize: 12
        font.weight: Font.DemiBold
        font.capitalization: Font.AllUppercase
        font.letterSpacing: 0.6
    }

    RowLayout {
        Layout.alignment: Qt.AlignHCenter
        spacing: 8

        IconButton {
            objectName: "turnLeft"
            iconName: "turn-left"
            tip: qsTr("Turn left (%1)").arg(turnLeftKey.nativeText)
            onClicked: root.editor.turn(3)
        }
        IconButton {
            objectName: "turnRight"
            iconName: "turn-right"
            tip: qsTr("Turn right (%1)").arg(turnRightKey.nativeText)
            onClicked: root.editor.turn(1)
        }
        IconButton {
            objectName: "mirror"
            iconName: "mirror"
            tip: qsTr("Mirror (%1)").arg(mirrorKey.nativeText)
            onClicked: root.editor.mirror()
        }
        IconButton {
            objectName: "level"
            iconName: "wand"
            tip: qsTr("Straighten automatically (%1)").arg(levelKey.nativeText)
            onClicked: root.level()
        }
    }

    ColumnLayout {
        Layout.fillWidth: true
        spacing: 6

        RowLayout {
            Layout.fillWidth: true

            Heading { text: qsTr("Straighten") }
            IconButton {
                id: perspective
                objectName: "perspective"
                visible: root.tilting
                implicitHeight: 32
                leftPadding: 7
                rightPadding: 7
                checkable: true
                iconName: "rotate-3d"
                tip: qsTr("Perspective")
                fill: checked ? Theme.controlPressed : "transparent"
                Accessible.expandable: true
                Accessible.expanded: checked
            }
            Item { Layout.fillWidth: true }
            AmountField {
                id: degrees
                objectName: "degrees"
                parts: 10
                from: -45 * parts
                to: 45 * parts
                Layout.preferredWidth: 116
                value: Math.round(root.editor.straightened * parts)
                textFromValue: (value, locale) => qsTr("%1°").arg(Number(value / degrees.parts).toLocaleString(locale, "f", 1))
                valueFromText: (text, locale) => degrees.read(text, locale, root.editor.straightened)
                validator: RegularExpressionValidator { regularExpression: /[-+−]?\d{0,2}([.,]\d?)?\s?°?/ }
                Accessible.name: qsTr("Straighten")
                onValueModified: {
                    root.editor.straighten(value / parts)
                    root.editor.settle()
                    // The photo may be too small for that much; and changing it replaced the binding.
                    value = Qt.binding(() => Math.round(root.editor.straightened * parts))
                }
            }
        }
        AppSlider {
            id: slider
            objectName: "straighten"
            Layout.fillWidth: true
            from: -45
            to: 45
            stepSize: 0.1
            neutral: 0
            value: root.editor.straightened
            Accessible.name: qsTr("Straighten")
            onMoved: {
                root.editor.straighten(value)
                value = Qt.binding(() => root.editor.straightened)
                if (!pressed)
                    root.editor.settle()
            }
            onPressedChanged: if (!pressed) root.editor.settle()
        }
        Repeater {
            model: [{ value: EditAmount.Setting.TiltVertical, label: qsTr("Vertical") },
                    { value: EditAmount.Setting.TiltHorizontal, label: qsTr("Horizontal") }]

            AmountSlider {
                required property var modelData
                objectName: "amount" + modelData.value
                Layout.fillWidth: true
                visible: root.tilting && perspective.checked
                editor: root.editor
                setting: modelData.value
                label: modelData.label
            }
        }
    }

    ColumnLayout {
        Layout.fillWidth: true
        spacing: 8

        Heading { text: qsTr("Ratio") }
        Flow {
            Layout.fillWidth: true
            spacing: 6

            Repeater {
                model: root.ratios

                Choice {
                    required property var modelData
                    objectName: "ratio" + modelData.value
                    text: modelData.label
                    chosen: root.editor.ratio === modelData.value
                    // The photo may be too small to be cut to it, which changes with the photo turned and straightened.
                    enabled: chosen || (root.editor.crop.width > 0 && root.editor.takesRatio(modelData.value))
                    onClicked: root.editor.setRatio(modelData.value)
                }
            }
        }
    }

    ColumnLayout {
        Layout.fillWidth: true
        spacing: 8

        Heading { text: qsTr("Orientation") }
        RowLayout {
            spacing: 6

            Repeater {
                model: [{ value: false, label: qsTr("Across"), icon: "across" }, { value: true, label: qsTr("Upright"), icon: "upright" }]

                Choice {
                    required property var modelData
                    objectName: modelData.icon
                    iconName: modelData.icon
                    text: modelData.label
                    enabled: root.editor.hasOrientation
                    chosen: enabled && root.editor.upright === modelData.value
                    onClicked: root.editor.setUpright(modelData.value)
                }
            }
        }
    }
}
