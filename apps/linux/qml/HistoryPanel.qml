pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import Elea

// Every state of a photo or video to go back to: the steps since it was opened, what was ever saved and the original.
FocusScope {
    id: root

    required property HistoryModel past
    // Whether they have pictures.
    property bool pictured: true

    signal closed()
    // A state is to be kept under a name, or not any more.
    signal keepRequested(int row)
    signal dropRequested(string name)

    ColumnLayout {
        anchors.fill: parent
        spacing: 0

        RowLayout {
            Layout.fillWidth: true
            Layout.leftMargin: 20
            Layout.rightMargin: 12
            Layout.preferredHeight: 40

            AppLabel {
                Layout.fillWidth: true
                text: qsTr("History")
                elide: Text.ElideRight
                color: Theme.text
                font.pixelSize: 16
                font.weight: Font.DemiBold
                Accessible.role: Accessible.Heading
            }
            IconButton {
                objectName: "closeHistory"
                iconName: "close"
                tip: qsTr("Close the history")
                onClicked: root.closed()
            }
        }
        AppLabel {
            Layout.fillWidth: true
            Layout.leftMargin: 20
            Layout.rightMargin: 20
            Layout.bottomMargin: 8
            text: qsTr("Going back keeps everything: what came later stays in the list.")
            wrapMode: Text.Wrap
            color: Theme.secondaryText
            font.pixelSize: 12
        }
        ListView {
            id: list

            // The entry the Tab key goes to; the arrow keys go on from there.
            property Item reached
            readonly property Item stop: list.reached ?? list.currentItem

            objectName: "historyList"
            Layout.fillWidth: true
            Layout.fillHeight: true
            focus: true
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            keyNavigationEnabled: true
            highlightMoveDuration: 0
            Accessible.role: Accessible.List
            Accessible.name: qsTr("History")
            ScrollBar.vertical: ScrollBar {}
            // What was saved may come only once the keys are here.
            onActiveFocusChanged: enter()
            onCountChanged: enter()

            function enter() {
                if (activeFocus && currentIndex < 0 && count > 0)
                    currentIndex = 0
            }

            model: root.past

            section.property: "saved"
            section.delegate: AppLabel {
                required property string section

                width: ListView.view.width
                leftPadding: 20
                rightPadding: 20
                topPadding: 12
                bottomPadding: 4
                text: section === "true" ? qsTr("Saved") : qsTr("Since you opened the editor")
                elide: Text.ElideRight
                color: Theme.secondaryText
                font.pixelSize: 12
                font.weight: Font.Medium
                Accessible.role: Accessible.Heading
            }

            delegate: ItemDelegate {
                id: entry

                required property int index
                required property string title
                required property string detail
                required property var picture
                required property bool current
                required property bool usable
                required property bool isStep
                required property int steps
                required property bool open
                // As what it is kept; empty for nothing.
                required property string keptAs
                required property bool keepable

                objectName: "state" + index
                width: ListView.view.width
                leftPadding: isStep ? 64 : 20
                rightPadding: 20
                topPadding: 6
                bottomPadding: 6
                hoverEnabled: true
                focusPolicy: list.stop === entry ? Qt.StrongFocus : Qt.NoFocus
                Accessible.role: Accessible.ListItem
                Accessible.name: title
                Accessible.description: [detail, current ? qsTr("Shown now") : ""].filter(part => part !== "").join(" · ")
                Accessible.selectable: true
                Accessible.selected: current
                onClicked: {
                    list.currentIndex = index
                    entry.forceActiveFocus(Qt.MouseFocusReason)
                    if (entry.usable)
                        root.past.choose(index)
                }
                onActiveFocusChanged: if (activeFocus) list.reached = entry
                Keys.onReturnPressed: entry.click()
                Keys.onEnterPressed: entry.click()
                Keys.onRightPressed: root.past.setOpen(index, true)
                Keys.onLeftPressed: root.past.setOpen(index, false)

                background: Rectangle {
                    anchors.fill: parent
                    anchors.leftMargin: entry.leftPadding - 8
                    anchors.rightMargin: 12
                    radius: 10
                    color: entry.current ? Theme.control : entry.hovered && entry.usable ? Theme.controlHover : "transparent"
                    border.width: entry.visualFocus ? 2 : 0
                    border.color: Theme.accent
                }

                contentItem: RowLayout {
                    spacing: 12

                    Rectangle {
                        visible: root.pictured
                        Layout.alignment: Qt.AlignTop
                        implicitWidth: entry.isStep ? 36 : 44
                        implicitHeight: implicitWidth
                        radius: 6
                        color: Theme.control
                        opacity: entry.usable ? 1 : 0.4

                        StylePicture {
                            anchors.fill: parent
                            radius: parent.radius
                            image: entry.picture
                        }
                    }
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 2

                        AppLabel {
                            Layout.fillWidth: true
                            text: entry.title
                            wrapMode: Text.Wrap
                            maximumLineCount: 2
                            elide: Text.ElideRight
                            color: entry.usable ? Theme.text : Theme.secondaryText
                            font.pixelSize: 13
                            font.weight: Font.Medium
                        }
                        AppLabel {
                            Layout.fillWidth: true
                            visible: text !== ""
                            text: entry.detail
                            wrapMode: Text.Wrap
                            color: Theme.secondaryText
                            font.pixelSize: 12
                        }
                        LeadingText {
                            objectName: "steps"
                            Layout.leftMargin: -leftPadding
                            visible: entry.steps > 0
                            implicitHeight: 28
                            // Of all entries only the one that is reached takes the Tab key.
                            focusPolicy: list.stop === entry ? Qt.TabFocus : Qt.NoFocus
                            text: entry.open ? qsTr("Hide the steps") : qsTr("%Ln step(s)", "", entry.steps)
                            pointing: entry.open ? -90 : 90
                            font.pixelSize: 12
                            onClicked: root.past.setOpen(entry.index, !entry.open)
                        }
                    }
                    Image {
                        visible: entry.current
                        source: Theme.icon("check")
                        sourceSize: Qt.size(18, 18)
                    }
                    IconButton {
                        objectName: "keep"
                        Layout.rightMargin: -8
                        visible: entry.keepable
                        implicitHeight: 36
                        focusPolicy: list.stop === entry ? Qt.TabFocus : Qt.NoFocus
                        iconName: entry.keptAs !== "" ? "bookmark-check" : "bookmark"
                        color: entry.keptAs !== "" ? Theme.text : Theme.secondaryText
                        tip: entry.keptAs !== "" ? qsTr("Don’t keep") : qsTr("Keep as version")
                        onClicked: {
                            if (entry.keptAs !== "")
                                root.dropRequested(entry.keptAs)
                            else
                                root.keepRequested(entry.index)
                        }
                    }
                }
            }

            footer: ColumnLayout {
                width: ListView.view.width
                spacing: 8

                AppBusyIndicator {
                    Layout.alignment: Qt.AlignHCenter
                    Layout.topMargin: 8
                    visible: root.past.loading
                    running: visible
                }
                AppLabel {
                    objectName: "historyProblem"
                    Layout.fillWidth: true
                    Layout.topMargin: 16
                    Layout.leftMargin: 20
                    Layout.rightMargin: 20
                    visible: root.past.problem !== Library.Problem.None
                    text: visible ? qsTr("What was saved before cannot be listed.") + " " + Library.describeLive(root.past.problem) : ""
                    wrapMode: Text.Wrap
                    color: Theme.secondaryText
                    font.pixelSize: 13
                    Accessible.role: Accessible.AlertMessage
                }
                IconButton {
                    objectName: "retryHistory"
                    Layout.leftMargin: 20
                    visible: root.past.problem !== Library.Problem.None
                    text: qsTr("Try Again")
                    fill: Theme.control
                    onClicked: root.past.load()
                }
            }
        }
    }
}
