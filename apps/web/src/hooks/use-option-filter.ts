import { Combobox } from '@base-ui/react'

/** Finds the options of a combobox by their label, or by `foundBy` where they have other names as well. */
export function useOptionFilter() {
  const { contains } = Combobox.useFilter({ multiple: true })
  return (option: { label: string; foundBy?: string }, query: string) => contains(option.foundBy ?? option.label, query)
}
