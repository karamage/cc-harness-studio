import { workbench } from './store';

/** どの画面からでも、ファイルをエディタで開いて画面を移す。App が `hc:show-editor` を受け取る。 */
export function openInEditor(path: string, line?: number | null) {
  workbench.openFile(path, { line });
  window.dispatchEvent(new CustomEvent('hc:show-editor'));
}
