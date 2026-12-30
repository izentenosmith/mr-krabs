import {
  CircleAlertIcon,
  InfoIcon,
  Loader2Icon,
  TriangleAlertIcon,
} from "lucide-react"
import { useTranslation } from "react-i18next"
import { Toaster as Sonner, type ToasterProps } from "sonner"

const ring = "focus-visible:ring-[3px]! focus-visible:ring-focus-ring!"

// MASTER §7.2: an error has the form errors' icon, a success has none (DEC-1007).
const Toaster = ({ ...props }: ToasterProps) => {
  const { t } = useTranslation()
  return (
    <Sonner
      containerAriaLabel={t("shell.notifications")}
      theme="system"
      className="toaster group"
      icons={{
        success: null,
        info: <InfoIcon className="size-4" />,
        warning: <TriangleAlertIcon className="size-4" />,
        error: <CircleAlertIcon className="text-destructive size-4" />,
        loading: <Loader2Icon className="size-4 animate-spin" />,
      }}
      // `!`: Sonner's own stylesheet is outside Tailwind's layers.
      toastOptions={{
        classNames: {
          toast: `shadow-md! ${ring}`,
          description: "text-muted-foreground!",
          actionButton: ring,
        },
      }}
      style={
        {
          zIndex: 100,
          "--normal-bg": "var(--popover)",
          "--normal-text": "var(--popover-foreground)",
          "--normal-border": "var(--border)",
          "--border-radius": "var(--radius)",
        } as React.CSSProperties
      }
      {...props}
    />
  )
}

export { Toaster }
