#pragma once

#include "assets.h"
#include "scrollmotion.h"
#include "selection.h"
#include "tilemarks.h"

#include <QColor>
#include <QElapsedTimer>
#include <QPointer>
#include <QQuickItem>
#include <QVariantList>
#include <QVariantMap>
#include <QtQml/qqmlregistration.h>

#include <array>
#include <atomic>
#include <deque>
#include <memory>
#include <mutex>
#include <utility>
#include <vector>

// Where every asset sits at one zoom level, in content coordinates.
struct TimelineGrid
{
    // Mosaic tiles may span two rows and fill gaps out of order, so a row records the lowest and
    // highest index of the tiles starting in it.
    struct Row
    {
        int first;
        int last;
        qreal y;
        qreal height;
        bool header; // a section header sits above the row
    };
    qreal nominal = 0; // typical tile size
    qreal contentHeight = 0;
    std::vector<Row> rows;
    std::vector<int> rowOf; // the row each tile starts in
    std::vector<float> x;
    std::vector<float> y;
    std::vector<float> width;
    std::vector<float> height;

    // The row covering y, or the nearest one.
    int rowAt(qreal y) const;
    QRectF rect(int index) const;
};

// The whole library as one virtualised grid, drawn straight into the scene graph. Zoom levels
// morph into each other; the photo under the pointer stays where it is.
class TimelineItem : public QQuickItem
{
    Q_OBJECT
    QML_NAMED_ELEMENT(Timeline)
    Q_PROPERTY(Assets *assets READ assets WRITE setAssets NOTIFY assetsChanged)
    Q_PROPERTY(qreal leftInset READ leftInset WRITE setLeftInset NOTIFY layoutChanged)
    Q_PROPERTY(qreal rightInset READ rightInset WRITE setRightInset NOTIFY layoutChanged)
    Q_PROPERTY(qreal topInset READ topInset WRITE setTopInset NOTIFY layoutChanged)
    Q_PROPERTY(qreal bottomInset READ bottomInset WRITE setBottomInset NOTIFY layoutChanged)
    Q_PROPERTY(qreal spacing READ spacing WRITE setSpacing NOTIFY layoutChanged)
    // Rows keep every photo's aspect ratio instead of square crops.
    Q_PROPERTY(bool justified READ justified WRITE setJustified NOTIFY layoutChanged)
    Q_PROPERTY(Sections sections READ sections WRITE setSections NOTIFY layoutChanged)
    Q_PROPERTY(qreal headerHeight READ headerHeight WRITE setHeaderHeight NOTIFY layoutChanged)
    // Day sections become month sections from this many columns on; 0 keeps them daily.
    Q_PROPERTY(int monthSectionsFrom READ monthSectionsFrom WRITE setMonthSectionsFrom NOTIFY layoutChanged)
    // Denser levels than this many columns drop their sections; 0 keeps sections at every level.
    Q_PROPERTY(int sectionsUpTo READ sectionsUpTo WRITE setSectionsUpTo NOTIFY layoutChanged)
    // Up to this many columns each section is a mosaic with some photos spanning two cells.
    // 0 turns the mosaic off.
    Q_PROPERTY(int mosaicUpTo READ mosaicUpTo WRITE setMosaicUpTo NOTIFY layoutChanged)
    // In a mosaic, the first photo of each day is shaded at the top for a label, and dayMarks lists it.
    Q_PROPERTY(bool markDays READ markDays WRITE setMarkDays NOTIFY layoutChanged)
    Q_PROPERTY(int zoomLevel READ zoomLevel WRITE setZoomLevel NOTIFY zoomLevelChanged)
    Q_PROPERTY(int zoomLevelCount READ zoomLevelCount CONSTANT)
    Q_PROPERTY(int columns READ columns NOTIFY zoomLevelChanged)
    Q_PROPERTY(int topIndex READ topIndex NOTIFY topIndexChanged)
    // Last photo in view above the bottom inset.
    Q_PROPERTY(int bottomIndex READ bottomIndex NOTIFY bottomIndexChanged)
    Q_PROPERTY(int hiddenIndex READ hiddenIndex WRITE setHiddenIndex NOTIFY hiddenIndexChanged)
    Q_PROPERTY(int selectedIndex READ selectedIndex WRITE setSelectedIndex NOTIFY selectedIndexChanged)
    // The same while something reads the screen, else -1: names are only worked out for whom they are read.
    Q_PROPERTY(int heardIndex READ heardIndex NOTIFY selectedIndexChanged)
    Q_PROPERTY(QColor selectionColor READ selectionColor WRITE setSelectionColor NOTIFY selectionColorChanged)
    // What is picked for an action. A click with Ctrl or Shift picks, a click while the selection is
    // active too, and so does sweeping across photos.
    Q_PROPERTY(Selection *selection READ selection WRITE setSelection NOTIFY selectionChanged)
    // Whether photos of the shared library are marked, which tells nothing where all of them are.
    Q_PROPERTY(bool marksShared READ marksShared WRITE setMarksShared NOTIFY marksSharedChanged)
    // The check mark on picked photos.
    Q_PROPERTY(QColor checkColor READ checkColor WRITE setCheckColor NOTIFY checkColorChanged)
    // Visible section headers: [{index, y, month}], y in item coordinates.
    Q_PROPERTY(QVariantList headers READ headers NOTIFY headersChanged)
    // The photos on screen that name their day, the first of each: [{index, x, y, width, taken}], in item coordinates;
    // taken is the width the marks at the top right need.
    Q_PROPERTY(QVariantList dayMarks READ dayMarks NOTIFY dayMarksChanged)
    // Start of every year: [{year, index, fraction}], fraction of the scrollable range.
    Q_PROPERTY(QVariantList yearMarks READ yearMarks NOTIFY yearMarksChanged)
    Q_PROPERTY(qreal scrollFraction READ scrollFraction NOTIFY scrolled)
    // Where the first tile begins and the last row ends, in item coordinates.
    Q_PROPERTY(qreal tilesTop READ tilesTop NOTIFY scrolled)
    Q_PROPERTY(qreal contentBottom READ contentBottom NOTIFY scrolled)
    Q_PROPERTY(bool moving READ moving NOTIFY movingChanged)
    // Average colour of what is on screen, eased so it drifts rather than flickers.
    Q_PROPERTY(QColor ambientColor READ ambientColor NOTIFY ambientColorChanged)

public:
    enum class Sections { None, Day, Month };
    Q_ENUM(Sections)

    explicit TimelineItem(QQuickItem *parent = nullptr);

    Assets *assets() const;
    void setAssets(Assets *assets);
    qreal leftInset() const;
    void setLeftInset(qreal inset);
    qreal rightInset() const;
    void setRightInset(qreal inset);
    qreal topInset() const;
    void setTopInset(qreal inset);
    qreal bottomInset() const;
    void setBottomInset(qreal inset);
    qreal spacing() const;
    void setSpacing(qreal spacing);
    bool justified() const;
    void setJustified(bool justified);
    Sections sections() const;
    void setSections(Sections sections);
    qreal headerHeight() const;
    void setHeaderHeight(qreal height);
    int monthSectionsFrom() const;
    void setMonthSectionsFrom(int columns);
    int sectionsUpTo() const;
    void setSectionsUpTo(int columns);
    int mosaicUpTo() const;
    bool markDays() const;
    void setMarkDays(bool mark);
    void setMosaicUpTo(int columns);
    int zoomLevel() const;
    void setZoomLevel(int level);
    int zoomLevelCount() const;
    int columns() const;
    int topIndex() const;
    int bottomIndex() const;
    int hiddenIndex() const;
    void setHiddenIndex(int index);
    int selectedIndex() const;
    void setSelectedIndex(int index);
    int heardIndex() const;
    QColor selectionColor() const;
    void setSelectionColor(const QColor &color);
    Selection *selection() const;
    void setSelection(Selection *selection);
    bool marksShared() const;
    void setMarksShared(bool marks);
    QColor checkColor() const;
    void setCheckColor(const QColor &color);
    QVariantList headers() const;
    QVariantList dayMarks() const;
    QVariantList yearMarks();
    qreal scrollFraction() const;
    qreal tilesTop() const;
    qreal contentBottom() const;
    bool moving() const;
    QColor ambientColor() const;

    // Positive steps zoom out (more columns), negative steps zoom in.
    Q_INVOKABLE void zoom(int steps);
    Q_INVOKABLE void zoomAt(int steps, qreal x, qreal y);
    Q_INVOKABLE QRectF tileRect(int index) const;
    Q_INVOKABLE void reveal(int index);
    // Scrolls so the row of the asset sits offset below the top inset.
    Q_INVOKABLE void scrollToIndex(int index, qreal offset);
    Q_INVOKABLE void scrollToFraction(qreal fraction);
    // The photo at the top after scrolling to the fraction, or -1 without photos.
    Q_INVOKABLE int topIndexAtFraction(qreal fraction) const;
    Q_INVOKABLE void fling(qreal velocity);
    Q_INVOKABLE void resetStats();
    Q_INVOKABLE QVariantMap stats();

signals:
    void assetsChanged();
    void layoutChanged();
    void zoomLevelChanged();
    void topIndexChanged();
    void bottomIndexChanged();
    void hiddenIndexChanged();
    void selectedIndexChanged();
    // The arrow keys took the cursor to another photo while something reads the screen.
    void stepped();
    void selectionColorChanged();
    void selectionChanged();
    void marksSharedChanged();
    void checkColorChanged();
    void headersChanged();
    void dayMarksChanged();
    void yearMarksChanged();
    void scrolled();
    void movingChanged();
    void ambientColorChanged();
    void activated(int index);
    void opened(int index);
    // A right click on a photo; the position is in item coordinates.
    void menuRequested(int index, QPointF position);

protected:
    QSGNode *updatePaintNode(QSGNode *oldNode, UpdatePaintNodeData *data) override;
    void geometryChange(const QRectF &newGeometry, const QRectF &oldGeometry) override;
    void itemChange(ItemChange change, const ItemChangeData &value) override;
    bool event(QEvent *event) override;
    void wheelEvent(QWheelEvent *event) override;
    void mousePressEvent(QMouseEvent *event) override;
    void mouseMoveEvent(QMouseEvent *event) override;
    void mouseReleaseEvent(QMouseEvent *event) override;
    void mouseDoubleClickEvent(QMouseEvent *event) override;
    void keyPressEvent(QKeyEvent *event) override;

private:
    struct Layout
    {
        std::shared_ptr<const TimelineGrid> grid;
        qreal scroll = 0;
    };

    static constexpr std::array kColumns{2, 3, 5, 8, 12, 18, 28, 44};

    std::shared_ptr<const TimelineGrid> gridFor(int level) const;
    Sections sectionsAt(int level) const;
    bool mosaicAt(int level) const;
    void placeMosaic(TimelineGrid &grid, int first, int end, int columns, qreal cell, qreal gap, qreal top,
                     bool header) const;
    Layout layout() const;
    static QRectF rectIn(const Layout &layout, int index);
    std::pair<int, int> visibleRange(const Layout &layout, qreal margin = 0) const;
    int indexAt(const Layout &layout, QPointF position) const;
    qreal maxScroll() const;
    int topIndexAt(qreal scroll) const;
    TileMarks marksOf(int index) const;
    void invalidateLayout();
    void assetsReset();
    void connectLoader();
    void setScroll(qreal scroll);
    void updateHeaders();
    bool updateAmbient(qreal dt);
    void setMoving(bool moving);
    void stopMotion();
    void updateSweep();
    // Scrolls while a sweep is dragged against the top or bottom edge; true if it did.
    bool scrollSweep(qreal dt);
    // Where an arrow key moves the keyboard cursor from `index`: one photo on, or to the photo in
    // the row above or below that is closest to it across.
    int neighbourOf(int index, int key) const;
    void tick();
    void recordFrame();

    QPointer<Assets> m_assets;
    // The asset at the top edge, found again after the assets are reloaded.
    qint64 m_topKey = -1;
    qreal m_leftInset = 0;
    qreal m_rightInset = 0;
    qreal m_topInset = 0;
    qreal m_bottomInset = 0;
    qreal m_spacing = 2;
    bool m_justified = false;
    Sections m_sections = Sections::None;
    qreal m_headerHeight = 48;
    int m_monthSectionsFrom = 0;
    int m_sectionsUpTo = 0;
    int m_mosaicUpTo = 0;
    bool m_markDays = false;
    int m_level = 3;
    qreal m_scroll = 0;
    int m_topIndex = 0;
    int m_bottomIndex = 0;
    int m_hiddenIndex = -1;
    int m_selectedIndex = -1;
    QColor m_selectionColor = Qt::white;
    QPointer<Selection> m_selection;
    bool m_marksShared = false;
    QColor m_checkColor = QColor(76, 141, 255);
    qreal m_direction = 1;
    mutable std::array<std::shared_ptr<const TimelineGrid>, kColumns.size()> m_grids;
    QVariantList m_headers;
    QVariantList m_dayMarks;
    std::vector<QRectF> m_dayShades;
    QVariantList m_yearMarks;
    bool m_yearMarksValid = false;
    // Missing thumbnails are asked for again once the library changed or the server is back: it may have them by now.
    bool m_retryMissing = false;
    bool m_moving = false;
    qint64 m_lastScrollNs = -1;
    std::array<qreal, 3> m_ambient{-1, 0, 0}; // negative until the first sample
    QColor m_ambientColor = QColor(26, 26, 26);

    ScrollMotion m_motion;
    qreal m_pinch = 0;
    int m_wheelZoom = 0;

    Layout m_morphFrom;
    qreal m_morphProgress = 1;

    QPointF m_pressPosition;
    bool m_pressStoppedMotion = false;
    bool m_sweeping = false;
    QPointF m_pointer;

    QElapsedTimer m_clock;
    qint64 m_lastTickNs = -1;
    QMetaObject::Connection m_tickConnection;
    QMetaObject::Connection m_frameConnection;
    QMetaObject::Connection m_loaderConnection;
    QMetaObject::Connection m_problemConnection;

    std::mutex m_frameMutex;
    struct FrameSample
    {
        qint64 time;
        bool continued; // the previous frame asked for this one; otherwise the gap is idle time
    };
    std::array<FrameSample, 4096> m_frames{};
    bool m_animating = false;
    // Whether the frame being rendered was produced by an animation, captured during sync so the
    // GUI thread running ahead to the next frame cannot mislabel it.
    std::atomic<bool> m_frameAnimating = false;
    bool m_previousFrameAnimating = false;
    size_t m_frameCount = 0;
    std::atomic<int> m_tilesDrawn = 0;
    std::atomic<int> m_texturesCached = 0;
};
