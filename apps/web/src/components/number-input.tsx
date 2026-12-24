import { NumberField as NumberFieldPrimitive } from '@base-ui/react/number-field'

import { withDecimalSign } from '@/lib/decimal'
import { getLocale } from '@/paraglide/runtime'

/**
 * The input of a number field, which reads a point as well as a comma as the decimal sign and refuses what is ambiguous.
 * Base UI drops the sign of the other language as one between thousands: 0.3 would be 3 in German. The field around it
 * needs the locale of the app and no grouping.
 */
export function NumberInput(props: Omit<NumberFieldPrimitive.Input.Props, 'onChange' | 'onPaste'>) {
  return (
    <NumberFieldPrimitive.Input
      {...props}
      onChange={(event) => {
        const input = event.currentTarget
        const text = withDecimalSign(input.value, getLocale() === 'de' ? ',' : '.')
        if (text === undefined) event.preventBaseUIHandler()
        else if (text !== input.value) {
          const caret = input.selectionStart
          input.value = text
          input.setSelectionRange(caret, caret)
        }
      }}
      // The browser pastes by itself, which is then a change like any other.
      onPaste={(event) => event.preventBaseUIHandler()}
    />
  )
}
