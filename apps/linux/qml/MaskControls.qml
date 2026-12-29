pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import Elea

// The masks of a photo, and what the chosen one of them changes.
ColumnLayout {
    id: root

    required property PhotoEditor editor
    required property MaskTool tool
    required property string brushKey
    required property string removeKey
    // Whether the server takes a range of colours, and whether the next click on the photo says which.
    required property bool colours
    required property bool tinting
    readonly property bool has: root.tool.chosen >= 0 && !root.tool.begins
    readonly property var amounts: [
        { value: EditAmount.Setting.Exposure, label: qsTr("Exposure"), step: 0.05 },
        { value: EditAmount.Setting.Contrast, label: qsTr("Contrast") },
        { value: EditAmount.Setting.Highlights, label: qsTr("Highlights") },
        { value: EditAmount.Setting.Shadows, label: qsTr("Shadows") },
        { value: EditAmount.Setting.Whites, label: qsTr("Whites") },
        { value: EditAmount.Setting.Blacks, label: qsTr("Blacks") },
        { value: EditAmount.Setting.Temperature, label: qsTr("Temperature"), track: Theme.temperatures },
        { value: EditAmount.Setting.Tint, label: qsTr("Tint"), track: Theme.tints },
        { value: EditAmount.Setting.Saturation, label: qsTr("Saturation") },
        { value: EditAmount.Setting.Texture, label: qsTr("Texture") },
        { value: EditAmount.Setting.Clarity, label: qsTr("Clarity") },
        { value: EditAmount.Setting.Dehaze, label: qsTr("Dehaze") }
    ]

    // The user wants to be rid of the chosen one.
    signal removed()
    signal tintingToggled()

    function kindName(kind: int): string {
        switch (kind) {
        case MaskTool.Kind.Gradient:
            return qsTr("Gradient")
        case MaskTool.Kind.Circle:
            return qsTr("Circle")
        default:
            return qsTr("Brush")
        }
    }

    function maskName(index: int): string {
        const name = root.tool.names[index]
        return name === undefined ? "" : root.kindName(name.kind) + " " + name.number
    }

    spacing: 6
    onVisibleChanged: if (visible) root.editor.expectDetail()

    component Tool: IconButton {
        implicitHeight: 36
        leftPadding: 8
        rightPadding: 8
    }
    component Toggle: Tool {
        required property bool on

        fill: on ? Theme.controlPressed : "transparent"
        Accessible.checkable: true
        Accessible.checked: on
    }
    component Note: AppLabel {
        Layout.fillWidth: true
        wrapMode: Text.Wrap
        color: Theme.secondaryText
        font.pixelSize: 13
    }

    RowLayout {
        Layout.fillWidth: true

        AppLabel {
            Layout.fillWidth: true
            text: qsTr("Masks")
            color: Theme.text
            font.pixelSize: 14
            font.weight: Font.Medium
        }
        Tool {
            id: addButton
            objectName: "addMask"
            enabled: root.tool.canAdd
            iconName: "plus"
            tip: enabled ? qsTr("Add a mask") : qsTr("A photo has at most %n masks.", "", root.tool.most)
            ToolTip.visible: hovered && !addMenu.visible
            onClicked: addMenu.open()

            AppMenu {
                id: addMenu
                objectName: "addMaskMenu"
                x: addButton.width - width
                y: addButton.height + 6

                AppMenuItem {
                    objectName: "addGradient"
                    iconName: "square-axis-horizontal"
                    text: root.kindName(MaskTool.Kind.Gradient)
                    onTriggered: root.tool.add(MaskTool.Kind.Gradient)
                }
                AppMenuItem {
                    objectName: "addCircle"
                    iconName: "circle-dashed"
                    text: root.kindName(MaskTool.Kind.Circle)
                    onTriggered: root.tool.add(MaskTool.Kind.Circle)
                }
                AppMenuItem {
                    objectName: "addBrush"
                    iconName: "brush"
                    text: root.kindName(MaskTool.Kind.Brush)
                    onTriggered: root.tool.beginBrush()
                }
            }
        }
    }
    Note {
        objectName: "noMasks"
        visible: root.tool.names.length === 0
        text: qsTr("A mask changes light and colour in one part of the photo only. Add one with the plus.")
    }
    Flow {
        Layout.fillWidth: true
        visible: root.tool.names.length > 0
        spacing: 6

        Repeater {
            model: root.tool.names.length

            Choice {
                required property int index
                objectName: "mask" + index
                text: root.maskName(index)
                chosen: root.tool.chosen === index
                onClicked: root.tool.choose(index)
            }
        }
    }
    RowLayout {
        Layout.fillWidth: true
        visible: root.has
        spacing: 2

        Item { Layout.fillWidth: true }
        Toggle {
            objectName: "showArea"
            on: root.tool.showsArea
            iconName: "eye"
            tip: qsTr("Show area")
            onClicked: root.tool.showsArea = !root.tool.showsArea
        }
        Toggle {
            objectName: "paint"
            visible: root.tool.kind !== MaskTool.Kind.Brush
            on: root.tool.painting
            iconName: "brush"
            tip: qsTr("Brush (%1)").arg(root.brushKey)
            onClicked: root.tool.painting = !root.tool.painting
        }
        Toggle {
            objectName: "invert"
            on: root.tool.inverted
            iconName: "contrast"
            tip: qsTr("Invert")
            onClicked: root.tool.invert()
        }
        Tool {
            id: moreButton
            objectName: "maskMore"
            iconName: "more"
            tip: qsTr("More")
            ToolTip.visible: hovered && !maskMenu.visible
            onClicked: maskMenu.open()

            AppMenu {
                id: maskMenu
                objectName: "maskMenu"
                x: moreButton.width - width
                y: moreButton.height + 6

                AppMenuItem {
                    objectName: "duplicateMask"
                    enabled: root.tool.canAdd
                    iconName: "copy"
                    text: qsTr("Duplicate")
                    onTriggered: root.tool.duplicate()
                }
                AppMenuSeparator {}
                AppMenuItem {
                    objectName: "removeMask"
                    iconName: "trash"
                    text: qsTr("Delete the mask")
                    hint: root.removeKey
                    onTriggered: root.removed()
                }
            }
        }
    }

    Note {
        visible: root.tool.begins
        text: qsTr("Paint over the part of the photo that is to change.")
    }
    ColumnLayout {
        objectName: "brushControls"
        Layout.fillWidth: true
        Layout.bottomMargin: 8
        visible: root.tool.painting
        spacing: root.spacing

        RowLayout {
            visible: root.has
            spacing: 6

            Choice {
                objectName: "paints"
                iconName: "brush"
                text: qsTr("Paint")
                chosen: !root.tool.erasing
                onClicked: root.tool.erasing = false
            }
            Choice {
                objectName: "erases"
                iconName: "eraser"
                text: qsTr("Erase")
                chosen: root.tool.erasing
                onClicked: root.tool.erasing = true
            }
        }
        ValueSlider {
            objectName: "brushSize"
            Layout.fillWidth: true
            label: qsTr("Size")
            value: root.tool.brushSize
            least: 1
            greatest: 100
            neutral: 50
            onMoved: value => root.tool.brushSize = value
        }
        ValueSlider {
            objectName: "brushSoftness"
            Layout.fillWidth: true
            label: qsTr("Soft edge")
            value: root.tool.softness
            least: 0
            greatest: 100
            neutral: 50
            onMoved: value => root.tool.softness = value
        }
        Note {
            objectName: "brushFull"
            visible: !root.tool.takesStroke
            text: qsTr("No further stroke fits: a mask has at most 100, and winding ones take more room.")
            Accessible.role: Accessible.AlertMessage
        }
        Rectangle {
            Layout.fillWidth: true
            Layout.topMargin: 4
            visible: root.has
            implicitHeight: 1
            color: Theme.hairline
        }
    }

    RowLayout {
        Layout.fillWidth: true
        visible: root.has
        spacing: 4

        AppLabel {
            text: qsTr("Brightness range")
            elide: Text.ElideRight
            color: Theme.text
            font.pixelSize: 14
            Accessible.ignored: true

            TapHandler { onDoubleTapped: range.reset() }
        }
        Toggle {
            objectName: "pickTint"
            Layout.preferredHeight: 32
            visible: root.colours
            on: root.tinting
            iconName: "pipette"
            tip: qsTr("Choose a colour in the photo for the mask")
            onClicked: root.tintingToggled()
        }
        Item { Layout.fillWidth: true }
        AppLabel {
            objectName: "rangeText"
            Layout.preferredWidth: 54
            text: Math.round(range.low) + "–" + Math.round(range.high)
            horizontalAlignment: Text.AlignRight
            color: Theme.text
            font.pixelSize: 13
            font.features: { "tnum": 1 }
            Accessible.ignored: true
        }
    }
    AppRangeSlider {
        id: range
        objectName: "brightnessRange"

        readonly property real low: root.tool.low
        readonly property real high: root.tool.high

        // Both at once, since neither goes beyond the other.
        function follow() {
            range.setValues(range.low, range.high)
        }

        function take() {
            root.tool.reshaping = true
            root.tool.setRange(range.first.value, range.second.value)
            if (!range.first.pressed && !range.second.pressed)
                root.tool.release()
        }

        Layout.fillWidth: true
        visible: root.has
        from: 0
        to: 100
        stepSize: 1
        firstName: qsTr("Brightness range, from")
        secondName: qsTr("Brightness range, up to")
        Component.onCompleted: range.follow()
        onLowChanged: range.follow()
        onHighChanged: range.follow()
        onReset: {
            root.tool.setRange(range.from, range.to)
            root.tool.release()
        }
        first.onMoved: range.take()
        second.onMoved: range.take()
        first.onPressedChanged: if (!range.first.pressed) root.tool.release()
        second.onPressedChanged: if (!range.second.pressed) root.tool.release()

        Connections {
            target: root.editor
            function onLeapt() { range.letGo() }
        }
    }
    ColumnLayout {
        objectName: "tintControls"
        Layout.fillWidth: true
        visible: root.tool.hasColour
        spacing: root.spacing

        Rectangle {
            Layout.fillWidth: true
            implicitHeight: 1
            color: Theme.hairline
        }
        RowLayout {
            Layout.fillWidth: true
            spacing: 10

            Rectangle {
                implicitWidth: 20
                implicitHeight: 20
                radius: 10
                color: root.tool.colour
                border.width: 1
                border.color: Theme.outline
            }
            AppLabel {
                Layout.fillWidth: true
                text: qsTr("Only this colour")
                elide: Text.ElideRight
                color: Theme.text
                font.pixelSize: 14
            }
            IconButton {
                objectName: "clearTint"
                implicitHeight: 32
                text: qsTr("Remove")
                onClicked: root.tool.clearColour()
            }
        }
        ValueSlider {
            id: tolerance
            objectName: "tolerance"
            Layout.fillWidth: true
            label: qsTr("Tolerance")
            value: root.tool.tolerance
            least: 0
            greatest: 100
            neutral: root.tool.usualTolerance
            onMoved: value => {
                root.tool.reshaping = true
                root.tool.tolerance = value
            }
            onSettled: root.tool.release()

            Connections {
                target: root.editor
                function onLeapt() { tolerance.letGo() }
            }
        }
        Rectangle {
            Layout.fillWidth: true
            implicitHeight: 1
            color: Theme.hairline
        }
    }
    AmountSlider {
        objectName: "amount" + setting
        Layout.fillWidth: true
        visible: root.has && root.tool.kind === MaskTool.Kind.Circle
        editor: root.editor
        mask: root.tool.chosen
        setting: EditAmount.Setting.MaskFeather
        label: qsTr("Soft edge")
        onMoved: root.tool.reshaping = true
        onSettled: root.tool.reshaping = false
    }
    Repeater {
        model: root.amounts

        AmountSlider {
            required property var modelData
            objectName: "maskAmount" + modelData.value
            Layout.fillWidth: true
            visible: root.has
            editor: root.editor
            mask: root.tool.chosen
            setting: modelData.value
            label: modelData.label
            step: modelData.step ?? 1
            track: modelData.track ?? []
            // Under the red of the area no change could be seen.
            onMoved: root.tool.showsArea = false
        }
    }
}
