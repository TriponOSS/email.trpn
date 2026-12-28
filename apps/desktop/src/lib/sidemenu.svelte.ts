export interface SideMenuItem {
  id: string;
  label: string;
  sub?: string;
  icon?: string;
  badge?: number;
  active?: boolean;
  disabled?: boolean;
  dot?: string;
}

export interface SideMenuSection {
  label?: string;
  items: SideMenuItem[];
}

/** Contextual sidebar dropdown registered by the active view. */
export interface SideMenu {
  title: string;
  sections: SideMenuSection[];
  footer?: { label: string };
  onselect: (id: string) => void;
  onfooter?: () => void;
}

export const sidemenu = $state<{ current: SideMenu | null }>({ current: null });
