import { Component, computed, inject, input } from '@angular/core';
import { RouterLink } from '@angular/router';
import { LucideDynamicIcon } from '@lucide/angular';
import { TOOLS, TOOL_GROUPS, toolPath, type ToolId } from '../../core/actions/tools';
import { Page } from '../../shared/ui/page';
import { Base64Tool } from './base64-tool';
import { DnsTool } from './dns-tool';
import { HttpTool } from './http-tool';
import { JsonTool } from './json-tool';
import { KeyTool } from './key-tool';
import { LogsTool } from './logs-tool';
import { PasswordTool } from './password-tool';
import { PortsTool } from './ports-tool';
import { RouteTool } from './route-tool';
import { TcpTool } from './tcp-tool';
import { TextTool } from './text-tool';
import { TlsTool } from './tls-tool';
import { ToolMemory } from './tool-memory';
import { UuidTool } from './uuid-tool';
import { WhoisTool } from './whois-tool';

/** Liste des outils, et celui qui est ouvert. Le code de chacun n'est chargé qu'à sa première ouverture. */
@Component({
  selector: 'app-toolbox-page',
  imports: [
    Base64Tool,
    DnsTool,
    HttpTool,
    JsonTool,
    KeyTool,
    LogsTool,
    LucideDynamicIcon,
    Page,
    PasswordTool,
    PortsTool,
    RouteTool,
    RouterLink,
    TcpTool,
    TextTool,
    TlsTool,
    UuidTool,
    WhoisTool,
  ],
  templateUrl: './toolbox.page.html',
})
export class ToolboxPage {
  protected readonly last = inject(ToolMemory).signal<ToolId>('last', 'tcp');
  /** Absent à l'ouverture de la boîte à outils : le dernier outil utilisé revient. */
  readonly tool = input<string>();
  protected readonly groups = TOOL_GROUPS;
  protected readonly path = toolPath;
  protected readonly current = computed(
    () => TOOLS.find(({ id }) => id === (this.tool() ?? this.last())) ?? TOOLS[0],
  );
}
