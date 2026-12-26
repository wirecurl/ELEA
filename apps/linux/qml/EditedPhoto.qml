pragma ComponentBehavior: Bound
import QtQuick
import Elea

// The photo of an editor as it lies and in its light and colour, as large as the crop of it is on screen.
Item {
    id: root

    required property PhotoEditor editor
    // Pixels of the screen for each of the photo.
    required property real scaling
    // Shows all of the frame around the crop.
    property bool whole: false
    // Whether it may be shown without its light and colour, and whether it is.
    property bool comparable: false
    property bool uncoloured: false
    readonly property bool ready: picture.ready
    // From where a point of the whole photo is on the screen to where it shows in the frame.
    readonly property matrix4x4 placing: {
        const [map, size] = [root.editor.placing, root.scaling]
        // Before there is a place for it.
        if (size <= 0)
            return Qt.matrix4x4()
        return Qt.matrix4x4(map.m11, map.m12, 0, map.m14 * size,
                            map.m21, map.m22, 0, map.m24 * size,
                            0, 0, 1, 0,
                            map.m41 / size, map.m42 / size, 0, map.m44)
    }

    clip: !root.whole
    layer.enabled: grain.shading
    // One pixel for each of the screen, also where the photo ends within one.
    layer.sourceRect: grain.grid
    layer.textureSize: grain.pixels
    layer.samplerName: "picture"
    layer.effect: ShaderEffect {
        property var pattern: grain
        property size covered: grain.covered
        property size size: Qt.size(grain.pixels.width, grain.pixels.height)
        property real amount: grain.amount
        fragmentShader: "qrc:/shaders/grain.frag.qsb"
    }

    Item {
        x: root.whole ? (parent.width - width) / 2 : -root.editor.crop.x * root.scaling
        y: root.whole ? (parent.height - height) / 2 : -root.editor.crop.y * root.scaling
        width: root.editor.frame.width * root.scaling
        height: root.editor.frame.height * root.scaling

        PhotoPreview {
            id: picture
            objectName: "picture"
            width: root.editor.photo.width * root.scaling
            height: root.editor.photo.height * root.scaling
            visible: ready && !root.uncoloured
            editor: root.editor
            transform: Matrix4x4 { matrix: root.placing }
            antialiasing: true
            // Each pixel is developed once, whatever moves.
            layer.enabled: ready
            layer.textureSize: pixels
            layer.smooth: true
        }
        Image {
            objectName: "uncoloured"
            width: picture.width
            height: picture.height
            visible: root.uncoloured
            source: root.comparable ? root.editor.original : ""
            transform: Matrix4x4 { matrix: root.placing }
            asynchronous: true
            antialiasing: true
        }
        VignetteLayer {
            objectName: "vignette"
            x: root.editor.crop.x * root.scaling
            y: root.editor.crop.y * root.scaling
            width: root.editor.crop.width * root.scaling
            height: root.editor.crop.height * root.scaling
            visible: picture.visible
            editor: root.editor
        }
    }
    GrainLayer {
        id: grain
        objectName: "grain"
        anchors.fill: parent
        // It goes by the crop, which changes meanwhile.
        visible: picture.visible && !root.whole
        editor: root.editor
    }
}
