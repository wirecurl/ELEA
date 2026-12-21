import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'

import './index.css'
import { PRODUCT_NAME } from './lib/product'
import { getLocale } from './paraglide/runtime'
import { App } from './app'
import { createAppRouter } from './router'

document.documentElement.lang = getLocale()
document.title = PRODUCT_NAME

const root = document.getElementById('root')
if (!root) throw new Error('index.html has no #root element')

createRoot(root).render(
  <StrictMode>
    <App router={createAppRouter()} />
  </StrictMode>,
)
