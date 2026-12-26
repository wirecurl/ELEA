#include "grainlayer.h"

#include "darkroom.h"

#include <QQuickWindow>
#include <QRunnable>
#include <QSGImageNode>
#include <QSGTexture>
#include <QSGTextureProvider>
#include <QThreadPool>

#include <utility>

// The pattern on the graphics card.
class GrainTexture final : public QSGTextureProvider
{
public:
    QSGTexture *texture() const override { return m_texture.get(); }

    void bring(QQuickWindow *window, const QImage &texels)
    {
        if (m_brought == texels.cacheKey())
            return;
        m_texture.reset(window->createTextureFromImage(texels, QQuickWindow::TextureIsOpaque));
        m_texture->setFiltering(QSGTexture::Nearest);
        m_brought = texels.cacheKey();
        emit textureChanged();
    }

private:
    std::unique_ptr<QSGTexture> m_texture;
    qint64 m_brought = 0;
};

namespace {

// Textures are given back where they were made.
class Release final : public QRunnable
{
public:
    explicit Release(std::unique_ptr<GrainTexture> texture)
        : m_texture(std::move(texture))
    {
    }

    void run() override { m_texture.reset(); }

private:
    std::unique_ptr<GrainTexture> m_texture;
};

// Of the strongest grain, for the shader.
QImage textureOf(const GrainLayer::Pattern &pattern, const QSize &size)
{
    using Pattern = GrainLayer::Pattern;
    return {(*pattern)->texels().data(), size.width(), size.height(), size.width() * qsizetype(4), QImage::Format_RGBX8888,
            [](void *kept) { delete static_cast<Pattern *>(kept); }, new Pattern(pattern)};
}

} // namespace

GrainLayer::GrainLayer(QQuickItem *parent)
    : QQuickItem(parent)
{
    setFlag(ItemHasContents);
}

GrainLayer::~GrainLayer() = default;

PhotoEditor *GrainLayer::editor() const
{
    return m_editor;
}

void GrainLayer::setEditor(PhotoEditor *editor)
{
    if (m_editor == editor)
        return;
    if (m_editor) {
        m_editor->disconnect(this);
        m_editor->darkroom()->disconnect(this);
    }
    m_editor = editor;
    ++m_photo;
    if (m_editor) {
        connect(m_editor, &PhotoEditor::opened, this, [this] { ++m_photo; });
        connect(m_editor, &PhotoEditor::changed, this, &GrainLayer::follow);
        connect(m_editor->darkroom(), &Darkroom::developed, this, &GrainLayer::follow);
    }
    follow();
    emit editorChanged();
}

bool GrainLayer::isShading() const
{
    return isVisible() && m_amount > 0 && !m_texels.isNull();
}

qreal GrainLayer::amount() const
{
    return m_amount;
}

QSizeF GrainLayer::covered() const
{
    return m_covered;
}

QSize GrainLayer::pixels() const
{
    return m_covered.toSize();
}

QRectF GrainLayer::grid() const
{
    if (!window())
        return {};
    return {QPointF(), pixels().toSizeF() / window()->effectiveDevicePixelRatio()};
}

bool GrainLayer::isTextureProvider() const
{
    return true;
}

QSGTextureProvider *GrainLayer::textureProvider() const
{
    // The one of a layer, should this be drawn into one itself.
    if (QQuickItem::isTextureProvider())
        return QQuickItem::textureProvider();
    if (!m_texture)
        m_texture = std::make_unique<GrainTexture>();
    return m_texture.get();
}

void GrainLayer::geometryChange(const QRectF &newGeometry, const QRectF &oldGeometry)
{
    QQuickItem::geometryChange(newGeometry, oldGeometry);
    measure();
}

void GrainLayer::itemChange(ItemChange change, const ItemChangeData &value)
{
    QQuickItem::itemChange(change, value);
    if (change == ItemSceneChange || change == ItemDevicePixelRatioHasChanged)
        measure();
    if (change == ItemVisibleHasChanged) {
        emit found();
        find();
    }
}

void GrainLayer::measure()
{
    const QSizeF covered = window() ? size() * window()->effectiveDevicePixelRatio() : QSizeF();
    if (std::exchange(m_covered, covered) == covered)
        return;
    emit coveredChanged();
    find();
}

void GrainLayer::follow()
{
    const qreal amount = m_editor ? m_editor->settings().amount(elea::bridge::LightSetting::Grain, 0) / 100 : 0;
    const bool was = isShading();
    if (std::exchange(m_amount, amount) != amount)
        emit amountChanged();
    if (was != isShading())
        emit found();
    update();
    find();
}

GrainLayer::Part GrainLayer::part() const
{
    return {m_photo, m_editor->crop(), m_editor->turned(), m_editor->isMirrored()};
}

bool GrainLayer::showsPicture() const
{
    return m_editor && m_amount > 0 && !m_picture.isNull() && m_pictured == part();
}

void GrainLayer::find()
{
    using elea::bridge::LightSetting;
    if (!isVisible() || m_amount == 0 || pixels().isEmpty() || !m_editor->library())
        return;
    if (m_busy) {
        m_stale = true;
        return;
    }
    const Shape shape{m_editor->settings().amount(LightSetting::GrainSize, 0),
                      m_editor->settings().amount(LightSetting::GrainRoughness, 0), pixels()};
    const Pattern known = shape == m_shape ? m_pattern : nullptr;
    const auto photo = m_editor->darkroom()->photo();
    const bool drawing = photo && !photo->drawn.isNull();
    if (!photo || (known && !drawing && !m_texels.isNull()))
        return;
    m_busy = true;
    m_stale = false;
    const auto finish = std::make_shared<const rust::Box<elea::bridge::Finish>>(m_editor->settings().finish());
    PhotoLibrary *library = m_editor->library();
    library->workers().start([library, self = QPointer(this), shape, known, finish, photo, drawing, part = part()] {
        const Pattern pattern = known ? known
                                      : std::make_shared<const rust::Box<elea::bridge::Grain>>(
                                            (*finish)->grain(quint32(shape.pixels.width()), quint32(shape.pixels.height())));
        QImage picture;
        QImage texels;
        if (drawing) {
            const QImage &drawn = photo->drawn;
            picture = toQImage((*finish)->draw({drawn.constBits(), size_t(drawn.sizeInBytes())}, quint32(drawn.width()),
                                               quint32(drawn.height()), **pattern));
        } else {
            texels = textureOf(pattern, shape.pixels);
        }
        // The library outlives its workers; this item may not.
        QMetaObject::invokeMethod(
            library, [self, shape, pattern, texels, picture, part] {
                if (self)
                    self->take(shape, pattern, texels, picture, part);
            },
            Qt::QueuedConnection);
    });
}

void GrainLayer::take(const Shape &shape, const Pattern &pattern, const QImage &texels, const QImage &picture,
                      const Part &part)
{
    m_busy = false;
    m_shape = shape;
    m_pattern = pattern;
    m_texels = texels;
    m_picture = picture;
    m_pictured = part;
    update();
    emit found();
    if (m_stale)
        find();
}

QSGNode *GrainLayer::updatePaintNode(QSGNode *oldNode, UpdatePaintNodeData *)
{
    if (!m_texels.isNull()) {
        if (!m_texture)
            m_texture = std::make_unique<GrainTexture>();
        m_texture->bring(window(), m_texels);
    }
    auto *node = static_cast<QSGImageNode *>(oldNode);
    if (!showsPicture()) {
        delete node;
        return nullptr;
    }
    const bool isNew = !node;
    if (isNew) {
        node = window()->createImageNode();
        node->setOwnsTexture(true);
        node->setFiltering(QSGTexture::Linear);
    }
    if (isNew || m_shown != m_picture.cacheKey()) {
        node->setTexture(window()->createTextureFromImage(m_picture, QQuickWindow::TextureIsOpaque));
        m_shown = m_picture.cacheKey();
    }
    node->setRect(boundingRect());
    return node;
}

void GrainLayer::releaseResources()
{
    if (m_texture)
        window()->scheduleRenderJob(new Release(std::move(m_texture)), QQuickWindow::BeforeSynchronizingStage);
}

void GrainLayer::invalidateSceneGraph()
{
    m_texture.reset();
}
