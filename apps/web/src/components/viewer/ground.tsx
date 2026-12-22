import { cn } from 'cn'
import { type Ref, useState } from 'react'

/** The ground under a photo: a soft glow of its colours from `image`, crossfading as the photo changes. */
export function Ground({ image, ref }: { image: string; ref?: Ref<HTMLDivElement> }) {
  // The glow before stays under the new one while that fades in.
  const [layers, setLayers] = useState([{ image, fades: false }])
  if (layers.at(-1)?.image !== image) setLayers([...layers.slice(-1), { image, fades: true }])
  return (
    <div ref={ref} aria-hidden className="absolute inset-0 overflow-hidden bg-viewer">
      {layers.map((layer) => (
        <div
          key={layer.image}
          className={cn(
            'absolute -inset-[15%] bg-cover bg-center opacity-(--viewer-glow-opacity) filter-(--viewer-glow)',
            layer.fades && 'animate-in duration-500 fade-in',
          )}
          style={{ backgroundImage: `url(${layer.image})` }}
        />
      ))}
      <div className="absolute inset-0 bg-radial from-viewer-veil from-25% to-viewer-vignette" />
    </div>
  )
}
