import { useEffect, useState } from 'react'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import { api, ago, DEPARTMENT, fmt, type Action, type Job } from '../api'
import type { PageProps } from '../App'
import { step, useListKeys } from '../keys'
import { Notice, PostProblem, ResultView } from '../parts'
import { Column, Header, ListItem } from '../shell'
import { Act, Dot, Empty, friendlyError, Section, Segmented, useFetch } from '../ui'

const STATE_COPY: Record<string, string> = { scheduled: 'Scheduled', executing: 'Posting now', done: 'Posted', failed: 'Not sent', cancelled: 'Cancelled', missed: 'Missed its time', unknown: 'Check the platform', resolved: 'Resolved' }
const STATE_TONE: Record<string, 'run' | 'ok' | 'bad' | 'faint'> = { scheduled: 'run', executing: 'run', done: 'ok', failed: 'bad', missed: 'bad', unknown: 'bad', cancelled: 'faint', resolved: 'faint' }
const PLATFORM: Record<string, string> = { linkedin: 'LinkedIn', x: 'X', reddit: 'Reddit' }

export default function Inbox({ tick, param, nav }: PageProps) {
  const tab = param === 'posts' || param === 'history' ? param : 'review'
  const inbox = useFetch<Job[]>('/inbox', tick)
  const history = useFetch<Job[]>(tab === 'history' ? '/jobs?limit=300' : null, tick)
  const actions = useFetch<Action[]>('/actions', tick)
  const fromUrl = param && /^\d+$/.test(param) ? Number(param) : null
  const [sel, setSel] = useState<number | null>(fromUrl)
  useEffect(() => { if (fromUrl !== null) setSel(fromUrl) }, [fromUrl]) // links and Ctrl+K while already here
  const list: Job[] = tab === 'review' ? inbox.data ?? [] : (history.data ?? []).filter(j => j.score !== null && !j.thread_id)
  // Keep what you're reading open after scoring it, even though it leaves the "To review" list.
  const [kept, setKept] = useState<Job | null>(null)
  const found = list.find(j => j.id === sel) ?? null
  useEffect(() => { if (found) setKept(found) }, [found])
  // Open the first result by default; single-key scoring still needs an explicit pick.
  const selected = found ?? (kept && kept.id === sel ? kept : null) ?? (sel === null ? list[0] ?? null : null)
  const picked = selected !== null && selected.id === sel
  useListKeys(d => setSel(s => Number(step(list.map(j => String(j.id)), s === null ? null : String(s), d)) || null), () => setSel(null))
  const posts = actions.data ?? []
  const [selPost, setSelPost] = useState<number | null>(null)
  const post = posts.find(a => a.id === selPost) ?? null
  const tabs = (
    <Segmented label="Inbox view" className="mx-3 mb-2" value={tab} onChange={v => nav(v === 'review' ? 'inbox' : `inbox/${v}`)}
      options={[['review', `To review ${inbox.data?.length ?? ''}`], ['posts', `Posts ${posts.filter(p => p.state === 'scheduled').length || ''}`], ['history', 'History']]} />
  )

  if (tab === 'posts') return (
    <>
      <Column title="Inbox">{tabs}<p className="px-4 py-2 text-sm text-muted-foreground">Every post you scheduled, newest first. Nothing is published without your confirmation, and a post is never retried on its own.</p></Column>
      <section className="flex min-w-0 flex-1 flex-col">
        <Header crumb="Inbox" title="Posts" />
        <div className="flex-1 overflow-auto">
          <Section f={actions}>{() => posts.length === 0 ? <Empty title="No posts yet.">Schedule a draft from To review, or a post card in Chat.</Empty> : (
            <Table>
              <TableHeader><TableRow><TableHead className="pl-5">State</TableHead><TableHead>Where</TableHead><TableHead>Text</TableHead><TableHead>When</TableHead><TableHead><span className="sr-only">Actions</span></TableHead></TableRow></TableHeader>
              <TableBody>{posts.map(a => (
                <TableRow key={a.id} role="button" onClick={() => setSelPost(a.id)} onKeyDown={e => e.key === 'Enter' && setSelPost(a.id)} tabIndex={0} aria-label={`Post to ${PLATFORM[a.platform]}, ${STATE_COPY[a.state] ?? a.state}`} className="cursor-pointer" data-state={selPost === a.id ? 'selected' : undefined}>
                  <TableCell className="pl-5"><span className="flex items-center gap-2"><Dot tone={STATE_TONE[a.state] ?? 'faint'} />{STATE_COPY[a.state] ?? a.state}</span></TableCell>
                  <TableCell className="text-muted-foreground">{PLATFORM[a.platform]}{a.subreddit ? `, r/${a.subreddit}` : ''}</TableCell>
                  <TableCell className="max-w-md truncate">{a.title ? `${a.title}: ` : ''}{a.text}</TableCell>
                  <TableCell className="whitespace-nowrap text-muted-foreground">{fmt(a.executed_at ?? a.run_at)}</TableCell>
                  <TableCell className="text-right" onClick={e => e.stopPropagation()}>{a.state === 'scheduled' && <Act variant="ghost" onRun={() => api(`/actions/${a.id}/cancel`, 'POST')}>Cancel</Act>}</TableCell>
                </TableRow>))}</TableBody>
            </Table>)}</Section>
        </div>
      </section>
      {post && <aside aria-label="Post details" className="w-[420px] shrink-0 overflow-auto border-l bg-card">{post.state === 'unknown' || post.state === 'missed' ? <PostProblem a={post} onChange={() => actions.reload()} /> : <PostDetail a={post} onClose={() => setSelPost(null)} />}</aside>}
    </>
  )

  return (
    <>
      <Column title="Inbox">
        {tabs}
        <Section f={tab === 'review' ? inbox : history}>{() => list.length === 0
          ? <p className="px-4 py-6 text-sm text-muted-foreground">{tab === 'review' ? 'Nothing to review. Research, ideas, reviews and drafts land here when they finish.' : 'Results you score are kept here.'}</p>
          : list.map(j => <ListItem key={j.id} selected={sel === j.id} tone={j.kind === 'drafts' ? 'needs' : tab === 'history' ? (j.score! > 0 ? 'ok' : 'faint') : 'run'} title={j.title} sub={`${DEPARTMENT[j.kind] ?? j.kind}${tab === 'history' ? `, ${j.score! > 0 ? 'useful' : 'not useful'}` : ''}`} meta={ago(j.finished_at)} onClick={() => setSel(j.id)} />)}
        </Section>
      </Column>
      <section className="flex min-w-0 flex-1 flex-col">
        <Header crumb="Inbox" title={selected?.title ?? (tab === 'history' ? 'History' : 'To review')} />
        <div className="flex-1 overflow-auto">
          {selected ? <ResultView key={selected.id} job={selected} active={picked} /> : <Empty title={tab === 'history' ? 'No scored results yet.' : 'Nothing to review.'}>{tab === 'history' ? 'Results you mark useful or not useful are kept here.' : 'Research, ideas, reviews and drafts land here when they finish.'}</Empty>}
        </div>
      </section>
    </>
  )
}

function PostDetail({ a, onClose }: { a: Action; onClose: () => void }) {
  return (
    <div className="flex h-full flex-col">
      <div className="flex-1 overflow-auto p-5">
        <p className="flex items-center gap-2 text-sm text-muted-foreground"><Dot tone={STATE_TONE[a.state] ?? 'faint'} />{STATE_COPY[a.state] ?? a.state}, {PLATFORM[a.platform]}{a.subreddit ? `, r/${a.subreddit}` : ''}</p>
        <h2 className="mt-1 mb-4 text-xl font-semibold tracking-tight">{a.state === 'done' ? `Posted ${fmt(a.executed_at)}` : `Goes out ${fmt(a.run_at)}`}</h2>
        {a.title && <p className="mb-2 font-medium">{a.title}</p>}
        <blockquote className="rounded-2xl border bg-background px-5 py-4 text-[15px] leading-7 whitespace-pre-wrap">{a.text}</blockquote>
        <p className="mt-2 text-xs text-muted-foreground tabular-nums">{a.text.length} characters</p>
        {a.error && <div className="mt-4"><Notice tone="bad">{friendlyError(a.error)}</Notice></div>}
        {a.state === 'scheduled' && <p className="mt-4 text-sm text-muted-foreground">To change the text or time, cancel it and schedule it again from its draft or chat card.</p>}
      </div>
      <div className="flex items-center gap-2 border-t p-4">
        {a.state === 'scheduled' && <Act variant="destructive" onRun={() => api(`/actions/${a.id}/cancel`, 'POST')}>Cancel this post</Act>}
        <span className="flex-1" /><button type="button" className="text-sm text-muted-foreground underline" onClick={onClose}>Close</button>
      </div>
    </div>
  )
}
