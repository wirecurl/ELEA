import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { CircleAlertIcon } from 'lucide-react'
import { type FormEvent, useState } from 'react'
import { toast } from 'sonner'

import { ConfirmIdentityDialog } from '@/components/account/confirm-identity-dialog'
import { Section } from '@/components/section'
import { TextField } from '@/components/text-field'
import { Alert, AlertDescription } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Card, CardContent } from '@/components/ui/card'
import { FieldGroup } from '@/components/ui/field'
import { Spinner } from '@/components/ui/spinner'
import {
  PASSWORD_MIN_BYTES,
  type PasswordChangeErrors,
  type PasswordChangeInput,
  validatePasswordChange,
} from '@/lib/account'
import { isApiError } from '@/lib/api/client'
import { changePassword, signInMethodsQuery } from '@/lib/api/endpoints'
import { errorMessage } from '@/lib/api/errors'
import { m } from '@/paraglide/messages'

const EMPTY: PasswordChangeInput = { current: '', password: '', confirmation: '' }

/** The field an error belongs to, when it is not about the whole form. */
function fieldOf(error: unknown): keyof PasswordChangeInput | undefined {
  if (isApiError(error, 'wrong_password')) return 'current'
  if (isApiError(error, 'invalid_password')) return 'password'
  return undefined
}

/**
 * Changing the own password, or setting one for an account that signs in only another way; `username` lets password
 * managers file the new one under the right account.
 */
export function PasswordSection({ username }: { username: string }) {
  const queryClient = useQueryClient()
  const methods = useQuery(signInMethodsQuery)
  const hasPassword = methods.data?.password !== false
  const [input, setInput] = useState(EMPTY)
  const [errors, setErrors] = useState<PasswordChangeErrors>({})
  const [confirming, setConfirming] = useState(false)

  const mutation = useMutation({
    mutationFn: changePassword,
    onSuccess: async () => {
      setInput(EMPTY)
      toast.success(hasPassword ? m.password_changed() : m.password_set())
      await queryClient.invalidateQueries({ queryKey: signInMethodsQuery.queryKey })
    },
    onError: (error) => {
      if (isApiError(error, 'confirmation_required')) setConfirming(true)
      const field = fieldOf(error)
      if (field !== undefined) setErrors({ [field]: errorMessage(error) })
    },
  })

  const field = (key: keyof PasswordChangeInput) => ({
    name: key,
    type: 'password',
    value: input[key],
    error: errors[key],
    onChange: (event: { target: { value: string } }) =>
      setInput((current) => ({ ...current, [key]: event.target.value })),
  })

  const send = () => {
    const result = validatePasswordChange(input, hasPassword)
    setErrors(result.errors ?? {})
    if (result.request) mutation.mutate(result.request)
  }

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    send()
  }

  const formError =
    mutation.isError && fieldOf(mutation.error) === undefined && !isApiError(mutation.error, 'confirmation_required')

  return (
    <Section
      title={hasPassword ? m.password_title() : m.password_set_title()}
      description={hasPassword ? m.password_description() : m.password_set_description()}
    >
      <Card>
        <CardContent>
          <form noValidate onSubmit={submit} className="flex flex-col gap-6">
            {formError && (
              <Alert variant="destructive">
                <CircleAlertIcon />
                <AlertDescription>{errorMessage(mutation.error)}</AlertDescription>
              </Alert>
            )}
            <input type="text" name="username" autoComplete="username" value={username} hidden readOnly />
            <FieldGroup>
              {hasPassword && (
                <TextField label={m.field_current_password()} autoComplete="current-password" {...field('current')} />
              )}
              <TextField
                label={m.field_changed_password()}
                description={m.account_password_hint({ min: PASSWORD_MIN_BYTES.toString() })}
                autoComplete="new-password"
                {...field('password')}
              />
              <TextField
                label={m.field_changed_password_confirmation()}
                autoComplete="new-password"
                {...field('confirmation')}
              />
            </FieldGroup>
            <Button type="submit" className="self-start" disabled={mutation.isPending}>
              {mutation.isPending && <Spinner data-icon="inline-start" />}
              {hasPassword ? m.password_submit() : m.password_set_submit()}
            </Button>
          </form>
        </CardContent>
      </Card>
      <ConfirmIdentityDialog
        open={confirming}
        onOpenChange={setConfirming}
        username={username}
        reason={m.confirm_reason_password()}
        onConfirmed={() => {
          setConfirming(false)
          send()
        }}
      />
    </Section>
  )
}
