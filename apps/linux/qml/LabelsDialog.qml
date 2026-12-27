pragma ComponentBehavior: Bound
import QtQuick
import Elea

// The stars and keywords of a photo to change. Each change holds at once.
AppDialog {
    id: root

    required property AssetInfo info
    // Undefined once the photo is gone.
    readonly property var labels: root.info.labels
    readonly property list<string> keywords: root.labels?.keywords ?? []

    onLabelsChanged: if (root.labels === undefined) root.close()

    title: qsTr("Stars and keywords")
    acceptText: qsTr("Done")
    cancellable: false
    onAboutToShow: field.reset()
    onOpened: field.edit()

    contentItem: Column {
        spacing: 12

        StarPicker {
            objectName: "starPicker"
            stars: root.labels?.stars ?? 0
            onChosen: stars => Library.rate(root.info.key, stars)
        }
        Flow {
            width: 400
            visible: root.keywords.length > 0
            spacing: 6

            Repeater {
                model: root.keywords

                KeywordChip {
                    id: keyword
                    required property string modelData
                    objectName: "keyword"
                    removable: true
                    text: keyword.modelData
                    onClicked: Library.label(root.info.key, keyword.modelData, false)
                }
            }
        }
        KeywordField {
            id: field
            taken: root.keywords
            onAdded: keyword => Library.label(root.info.key, keyword, true)
            onFinished: root.accept()
        }
    }
}
