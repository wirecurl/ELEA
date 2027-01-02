pragma ComponentBehavior: Bound
import QtQuick
import Elea

// Lies over the crop of a photo and shows who in it can be chosen for a mask.
MouseArea {
    id: root

    required property PhotoEditor editor
    required property MaskTool tool
    required property real scaling
    // As EditedPhoto has it.
    required property matrix4x4 placing
    // Who is pointed at, here or elsewhere, by their index; -1 for nobody.
    required property int pointed
    // Who of them the pointer is on here.
    readonly property int at: root.containsMouse && root.tool.persons.length > 0 ? root.personAt(root.mouseX, root.mouseY) : -1

    clip: true
    hoverEnabled: true
    cursorShape: root.tool.persons[root.pointed]?.free ? Qt.PointingHandCursor : Qt.ArrowCursor
    onClicked: mouse => root.tool.choosePerson(root.personAt(mouse.x, mouse.y))

    function personAt(x: real, y: real): int {
        return root.tool.personAt(Qt.point(root.editor.crop.x + x / root.scaling, root.editor.crop.y + y / root.scaling))
    }

    Item {
        x: -root.editor.crop.x * root.scaling
        y: -root.editor.crop.y * root.scaling

        Repeater {
            model: root.tool.persons.length

            PersonLayer {
                required property int index
                readonly property var facts: root.tool.persons[index]

                objectName: "personArea" + index
                width: root.editor.photo.width * root.scaling
                height: root.editor.photo.height * root.scaling
                transform: Matrix4x4 { matrix: root.placing }
                tool: root.tool
                person: facts?.person ?? -1
                color: Theme.maskArea
                opacity: index === root.pointed ? 1 : root.pointed >= 0 || !facts?.free ? 0.15 : 0.5
            }
        }
        Repeater {
            model: root.tool.persons.length

            PersonLetter {
                required property int index
                readonly property var facts: root.tool.persons[index]

                objectName: "personMark" + index
                x: (facts?.mark.x ?? 0) * root.scaling - width / 2
                y: (facts?.mark.y ?? 0) * root.scaling - height / 2
                visible: facts?.marked ?? false
                letter: facts?.letter ?? ""
                pointed: index === root.pointed
            }
        }
    }
}
