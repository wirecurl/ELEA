pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import Elea

// Asks for a look or preset for several photos, shown on the first of them, lays it over them, and then says to which
// it could not be fitted. Closing it stops what is on its way.
AppDialog {
    id: root

    required property LookRun run
    // Where the photos were picked.
    required property Assets assets
    // Why the last run failed; empty while nothing did.
    property string failure
    // Whether some photos have it by now.
    property bool saved: false
    readonly property bool late: run.missed > 0
    readonly property bool failed: draft.status === PhotoEditor.Status.Failed

    // Every photo has the look already.
    signal unchanged()

    function ask() {
        root.failure = ""
        root.saved = false
        // Closed before, so that one opened a second time is as it is now.
        draft.key = root.run.example(false)
        root.open()
        controls.forceActiveFocus()
    }

    title: root.late ? (root.run.reason === EditLooks.Problem.NotReady ? qsTr("%Ln photo(s) are not ready yet", "", root.run.missed)
                                                                       : qsTr("The look could not be fitted to %Ln photo(s)", "", root.run.missed))
                     : qsTr("Look for %Ln photo(s)", "", root.run.count)
    acceptText: root.late ? qsTr("Try again")
                : root.run.count === 1 ? qsTr("Apply") : qsTr("Apply to %Ln photo(s)", "", root.run.count)
    rejectText: root.late ? qsTr("Close") : qsTr("Cancel")
    acceptable: controls.styled && !root.run.running
    waits: true
    width: Math.min(640, (parent?.width ?? 640) - 32)
    height: root.late ? implicitHeight : Math.min(860, (parent?.height ?? 860) - 32)
    onApplied: {
        root.failure = ""
        root.run.start(draft)
    }
    onClosed: {
        root.run.stop()
        draft.key = -1
    }

    Connections {
        target: root.run
        function onSaved() {
            root.saved = true
        }
        function onFinished() {
            if (root.late)
                return
            root.close()
            if (!root.saved)
                root.unchanged()
        }
        function onFailed(problem, details) {
            root.failure = Library.describeLive(problem) + (problem === Library.Problem.Other && details !== "" ? " " + details : "")
        }
    }

    PhotoEditor {
        id: draft
        objectName: "draft"
        library: Library
        onOpened: {
            // Another one may be kept here.
            const kept = root.failed ? root.run.example(true) : -1
            if (kept >= 0)
                key = kept
        }
    }

    component Note: Label {
        Layout.fillWidth: true
        visible: text !== ""
        wrapMode: Text.Wrap
        color: Theme.secondaryText
        font.pixelSize: 13
    }

    contentItem: ColumnLayout {
        spacing: 12

        Note {
            objectName: "description"
            text: {
                if (!root.late)
                    return qsTr("The look is fitted to each photo on its own.")
                const reason = root.run.reason === EditLooks.Problem.NotReady
                             ? qsTr("%1 is still preparing them, so the look was not laid over them.").arg(Application.displayName)
                             : root.run.reason === EditLooks.Problem.Offline
                             ? qsTr("The server cannot be reached, and what is needed to fit the look to them is not kept here. They are as they were.")
                             : qsTr("They cannot be read right now, so the look was not laid over them.")
                return root.saved ? reason + " " + qsTr("Everything else is done.") : reason
            }
        }
        Note {
            objectName: "leftOut"
            visible: !root.late && text !== ""
            text: [root.run.videos > 0 ? qsTr("%Ln video(s) are left out.", "", root.run.videos) : "",
                   root.run.later > 0 ? qsTr("%Ln photo(s) edited with a newer version of %1 are left out.", "", root.run.later).arg(Application.displayName) : "",
                   root.run.others > 0 ? qsTr("%Ln item(s) from others are left out.", "", root.run.others) : ""]
                  .filter(text => text !== "").join(" ")
        }

        ColumnLayout {
            visible: root.late
            spacing: 6

            Repeater {
                model: root.run.named

                Label {
                    id: name

                    required property var modelData
                    readonly property int index: root.assets.indexOfKey(modelData)

                    Layout.fillWidth: true
                    // Without the server only the time is known.
                    text: info.fileName !== "" ? info.fileName
                        : index >= 0 ? qsTr("Photo of %1, %2").arg(root.assets.dateText(index, Assets.Day)).arg(root.assets.timeText(index))
                        : qsTr("Photo")
                    elide: Text.ElideMiddle
                    color: Theme.text
                    font.pixelSize: 14

                    AssetInfo {
                        id: info
                        library: Library
                        key: name.modelData
                        detailed: true
                    }
                }
            }
            Note {
                readonly property int more: root.run.missed - root.run.named.length
                text: more > 0 ? qsTr("and %Ln more", "", more) : ""
            }
        }

        Rectangle {
            id: canvas

            readonly property real scaling: Math.max(0, Math.min(width / draft.crop.width, height / draft.crop.height))

            Layout.fillWidth: true
            Layout.preferredHeight: Math.max(120, root.height * 0.32)
            visible: !root.late
            radius: 12
            color: Theme.viewerBackground

            EditedPhoto {
                id: photo
                anchors.centerIn: parent
                width: draft.crop.width * canvas.scaling
                height: draft.crop.height * canvas.scaling
                editor: draft
                scaling: canvas.scaling
            }
            AppBusyIndicator {
                anchors.centerIn: parent
                running: root.visible && !root.failed && !photo.ready
            }
            PictureNote {
                id: note
                anchors.horizontalCenter: parent.horizontalCenter
                anchors.bottom: parent.bottom
                anchors.bottomMargin: 12
                maximumWidth: canvas.width - 32
                text: note.said
            }
            Label {
                anchors.centerIn: parent
                width: parent.width - 48
                visible: root.failed
                text: visible ? Library.describeLive(draft.problem) : ""
                wrapMode: Text.Wrap
                horizontalAlignment: Text.AlignHCenter
                color: Theme.secondaryText
                font.pixelSize: 14
            }
        }
        ControlsPage {
            id: page
            Layout.fillWidth: true
            Layout.fillHeight: true
            // As far to the edges as its content may reach over them.
            Layout.margins: -slack
            visible: !root.late
            enabled: !root.run.running

            LookControls {
                id: controls
                objectName: "lookControls"
                x: page.slack
                y: x
                width: page.availableWidth - 2 * x
                editor: draft
                columns: 5
                forMany: true
                active: root.visible && !root.late && !root.run.running
                onSaid: text => note.say(text)
                onOpened: item => page.show(item)
            }
        }

        RowLayout {
            objectName: "progress"
            visible: root.run.running && to > 1
            // What the controls above reach over them.
            Layout.topMargin: page.visible ? page.slack : 0
            spacing: 12
            readonly property int to: root.late ? root.run.missed : root.run.count

            AppProgressBar {
                Layout.fillWidth: true
                to: parent.to
                value: root.run.done
                Accessible.name: qsTr("Progress")
            }
            Label {
                text: qsTr("%1 of %2").arg(Number(root.run.done).toLocaleString(Qt.locale(), "f", 0))
                                      .arg(Number(parent.to).toLocaleString(Qt.locale(), "f", 0))
                color: Theme.secondaryText
                font.pixelSize: 13
                font.features: { "tnum": 1 }
            }
        }
        Note {
            objectName: "failure"
            text: root.failure
            color: Theme.danger
            Accessible.role: Accessible.AlertMessage
        }
    }
}
