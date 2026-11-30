// @fgsa/ui: shared React UI of FG-Scaler Assistant.
// CSS is imported by the apps explicitly: "@fgsa/ui/fonts.css" and "@fgsa/ui/theme.css" (component CSS comes with
// each component). Everything is scoped to the wrapper element `ThemeProvider` renders.

// theme and tokens
export {
  Portal,
  THEME_ATTRIBUTE,
  ThemeProvider,
  resolveTheme,
  usePrefersDark,
  useResolvedTheme,
  useTheme,
  type ResolvedTheme,
  type ThemePreference,
  type ThemeProviderProps,
} from "./theme";
export * as tokens from "./tokens";
export { breakpoints, color, colors, concepts, cssVar, fonts, gradients, motion, radius, size, space, typeScale, type ColorToken } from "./tokens";

// i18n
export * from "./i18n";

// icons and primitives
export { Icon, iconNames, type IconName, type IconProps, type IconSize } from "./components/Icon";
export { Spinner, type SpinnerProps } from "./components/Spinner";
export { Tooltip, type TooltipProps } from "./components/Tooltip";
export { Button, type ButtonProps, type ButtonVariant } from "./components/Button";
export { IconButton, type IconButtonProps } from "./components/IconButton";
export { Switch, type SwitchProps } from "./components/Switch";
export { Segmented, type SegmentedOption, type SegmentedProps } from "./components/Segmented";
export { Segmented as SegmentedControl } from "./components/Segmented";
export { Checkbox, Radio, type CheckboxProps, type RadioProps } from "./components/Checkbox";
export { Slider, type SliderProps } from "./components/Slider";
export { NumberField, type NumberFieldProps } from "./components/NumberField";
export { Select, type SelectOption, type SelectProps } from "./components/Select";
export { Menu, type MenuEntry, type MenuProps } from "./components/Menu";
export { SearchField, type SearchFieldProps } from "./components/SearchField";
export { FilterChip, FilterChips, FilterGroup, type FilterChipProps, type FilterGroupProps, type FilterOption } from "./components/FilterChips";
export { Field, type FieldIds, type FieldProps } from "./components/Field";
export { ProgressBar, type ProgressBarProps } from "./components/ProgressBar";

// status and labels
export { StatusChip, type ChipTone, type StatusChipProps } from "./components/StatusChip";
export { StatusPill, statusKinds, statusSpecs, type StatusKind, type StatusPillProps } from "./components/StatusPill";
export { Pill, type PillProps } from "./components/Pill";
export { Tag, type TagKind, type TagProps } from "./components/Tag";
export { LauncherBadge, MergedLaunchers, type LauncherBadgeProps, type LauncherKind, type MergedLaunchersProps } from "./components/LauncherBadge";
export { LauncherStatusPill, type LauncherId, type LauncherState, type LauncherStatusPillProps, type WriteMode } from "./components/LauncherStatusPill";
export { SlotChip, SlotRow, type Concept, type SlotChipProps, type SlotRowProps, type SlotState } from "./components/SlotChip";
export { SlotChip as ConceptSlot } from "./components/SlotChip";
export { SlotPopover, type SlotPopoverProps } from "./components/SlotPopover";
export { StateLine, type StateLineProps } from "./components/StateLine";
export { LiveStatus, type LiveItem, type LiveResult, type LiveStatusProps } from "./components/LiveStatus";

// navigation
export { Tabs, TabPanel, panelDomId, tabDomId, type TabItem, type TabPanelProps, type TabsProps } from "./components/Tabs";
export { TopNav, type TopNavProps } from "./components/TopNav";
export { AppShell, type AppShellProps } from "./components/AppShell";

// cards and lists
export { GameCover, coverIndex, type GameCoverProps } from "./components/GameCover";
export { GameCard, GameCardList, type CardStripe, type GameCardListProps, type GameCardProps } from "./components/GameCard";
export { RadioCardList, type RadioCardListProps, type RadioCardOption } from "./components/RadioCardList";
export { RadioCardList as BackendOptionList } from "./components/RadioCardList";
export { Panel, ConceptPanel, type ConceptPanelProps, type PanelProps } from "./components/Panel";
export { CollapsibleSection, type CollapsibleSectionProps } from "./components/CollapsibleSection";
export { ExplainBox, type ExplainBoxProps } from "./components/ExplainBox";
export { KeyValueList, type KeyValueListProps, type KeyValueRow } from "./components/KeyValueList";
export { DownloadTable, type DownloadItem, type DownloadTableProps } from "./components/DownloadTable";
export { WarningText, type WarningTextProps } from "./components/WarningText";
export { StepList, type Step, type StepListProps, type StepState } from "./components/StepList";
export { ComponentRow, type ComponentRowProps } from "./components/ComponentRow";
export { PickRow, type PickRowProps } from "./components/PickRow";
export { ShaderItem, ShaderList, ShaderParams, type ShaderEffect, type ShaderItemProps, type ShaderListProps, type ShaderParam, type ShaderParamsProps, type ShaderParamValue } from "./components/ShaderList";
export { PowerSetSwitcher, type PowerSetId, type PowerSetSwitcherProps } from "./components/PowerSetSwitcher";

// bars, dialogs and messages
export { PlanBar, type PlanBarProps } from "./components/PlanBar";
export { PendingBar, PendingBar as PendingChangesBar, type PendingBarProps } from "./components/PendingBar";
export { Dialog, ConfirmDialog, type ConfirmDialogProps, type DialogAction, type DialogProps, type DialogTone } from "./components/Dialog";
export { Wizard, WizardStep, type WizardProps, type WizardStepInfo, type WizardStepProps } from "./components/Wizard";
export { Banner, type BannerProps, type BannerTone } from "./components/Banner";
export { Toast, type ToastProps, type ToastTone } from "./components/Toast";
export { OverlayCard, OverlayCard as OverlayToast, type OverlayCardProps } from "./components/OverlayCard";
export { LogDrawer, LogDrawer as ActivityDrawer, type LogDrawerProps, type LogEntry } from "./components/LogDrawer";
export { EmptyState, type EmptyStateProps } from "./components/EmptyState";

// helpers for apps that build their own roving or dismissable pieces
export { cx, nextIndex, useControllable, useDismiss, useFocusTrap } from "./components/util";

// backend RPC client (typed methods, events, errors, mock and JSON-RPC line transports)
export * as api from "./api";
