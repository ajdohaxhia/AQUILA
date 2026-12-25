# Copyright (C) 2026 Michael Lane
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

"""Guide retrieval acceptance cases: user questions, not copies of index internals."""
import json
import os
from pathlib import Path
import tempfile
import unittest
from local_chat import Chat

CASES = [
 ('How do I upgrade from build 2026112502?', 'Upgrade from build 2026112502'),
 ('How do I bring an Arranger song to a second computer?', 'Bring an Arranger song to a second computer'),
 ('How do I select multiple mixer channels?', 'Select multiple Mixer channels'),
 ('Can I select several mixer tracks at once?', 'Select multiple Mixer channels'),
 ('How do I route multiple mixer channels to a bus?', 'Route multiple Mixer channels to a bus'),
 ('How do I solo selected mixer tracks and their buses?', 'Solo a Mixer selection'),
 ('How do I insert several Mixer tracks?', 'Insert and reorder Mixer tracks'),
 ('How do I lock a mixer channel?', 'Lock a Mixer channel'),
 ('How do I make a kick duck the bass with Quick Sidechain?', 'Quick Sidechain'),
 ('How many effects slots can a mixer channel have?', 'Expand and navigate'),
 ('How do I fill all channels with a channel strip?', 'Fill Mixer inserts'),
 ('What happens when I remove a Channel Strip rack?', 'Understand Channel Strip view processing'),
 ('How do I route one shared audio clip independently?', 'Route shared audio clips independently'),
 ('Does headphone correction affect my export?', 'headphone'),
 ('Why does a plugin stop after an idle gap with Smart disable?', 'Smart disable'),
 ('How do I open menus on hover?', 'Open menus by hovering'),
 ('Where can I change Main GUI scaling?', 'Setting: Main GUI scaling'),
 ('What is the default Recording offset?', 'Setting: Recording offset'),
 ('How do I restore an overridden keyboard shortcut?', 'shortcut'),
 ('What is the maximum size of a Controls action sequence?', 'action sequence'),
 ('How do I import an lsa action script?', 'portable action script'),
 ('How do I generate missing plugin preview pictures?', 'plugin preview pictures'),
 ('How do I replace an instrument from the plugin picker?', 'Plugin Picker destination'),
 ('How do I set sampler arp gate and repeat?', 'Sampler arpeggios'),
 ('How do I disable sampler echoes?', 'Sampler arpeggios'),
 ('How do I draw Wave LFO modulation?', 'Wave modulation'),
 ('Are Wave wavetable drafts saved before Apply?', 'Wave wavetable draft'),
 ('How do I extract a Wave table from a recording?', 'Extract a Wave table'),
 ('How do I change root pitch for Wave recordings?', 'Wave recordings'),
 ('How do I change Plasma oversampling quality?', 'Plasma effects'),
 ('How do I import a Serum preset into Plasma?', 'Plasma presets'),
 ('How do I program Plasma phrases?', 'Plasma arpeggiator'),
 ('How do I record automation in Touch or Latch mode?', 'Record automation'),
 ('Why does my knob jump when I press play?', 'knob moves'),
 ('How do I follow an audio level to control a parameter?', 'Follow or duck'),
 ('How do I change the color of existing Piano Roll notes?', 'note colors'),
 ('How do I select a pitch range in Piano Roll?', 'Select notes, a pitch range'),
 ('How do I record microphone audio?', 'Record a microphone'),
 ('How do I fix recordings that land early or late?', 'recordings that land early'),
 ('How do I freeze a track to save CPU?', 'Freeze or bounce'),
 ('How do I export a seamless loop with effect tails?', 'seamless loop'),
 ('How do I export mixer stems?', 'Export mixer stems'),
 ('Does collaboration send my plugins to other people?', 'collaboration shares'),
 ('How do I resolve a collaboration conflict?', 'collaboration conflicts'),
 ('Does Save As change flp to lmn?', 'project formats'),
 ('How do I recover a missing plugin?', 'Recover a missing plugin'),
 ('How do I change master assistant ceiling?', 'Master Assistant'),
 ('Can I choose a custom colour on individual Playlist track headers?', 'Color a Playlist track header'),
 ('Where do I change Fine grid line thickness?', 'Playlist grid lines'),
 ('Why does a sample from the Browser sound quieter on my ML Drums pad?', 'Why an ML Drums pad sounds different'),
 ('How do I stop clicks when I trim the end of an ML Drums sample?', 'Stop clicks at ML Drums sample edges'),
 ('How do I send ML Drums pads to separate Mixer inserts?', 'Send ML Drums pads to separate Mixer inserts'),
 ('How can I type a pattern time signature numerator in the Piano Roll?', 'Choose the right time signature in the Piano Roll'),
 ('What does GR on the ML LA2AA VU needle mean?', 'Read the ML 11766 and ML LA2AA meters'),
 ('Mix Assistant Mix It is greyed out', 'Troubleshoot Mix Assistant'),
 ('How do I resize the Playlist after minimizing and restoring the workspace?', 'Troubleshoot an editor that opens offscreen or too narrow'),
 ('How do I build Arranger sections from my own beat?', 'Build Arranger sections from your own beat'),
 ('How do I snap trimmed Playlist clip edges to the grid?', 'Trim Playlist clips on absolute grid lines'),
 ('How do I snap Sampler stretch pitch to 100 cents?', 'Snap and type ML Sampler stretch pitch'),
 ('How do I trigger a Time Shaper pad at the next bar?', 'Trigger ML Time Shaper pads during a performance'),
 ('How do I reduce harsh resonances with ML EQ?', 'Reduce harsh resonances with ML EQ'),
 ('How do I preview a Mixer output in ARA?', 'Analyze a Mixer output in ARA'),
 ('How do I fix clipped audio?', 'Repair clipped, noisy and echoing audio'),
 ('How do I remove background noise from a recording?', 'Repair clipped, noisy and echoing audio'),
 ('How do I take room reverb out of a vocal clip?', 'Repair clipped, noisy and echoing audio'),
]

class GuideTests(unittest.TestCase):
 @classmethod
 def setUpClass(cls):
  cls.chat=Chat(1,'test',Path(os.environ['ML_HELPER_GUIDE']))
 def test_questions_find_relevant_instructions(self):
  for query, expected in CASES:
   with self.subTest(question=query):
    found=self.chat.sources(query)
    self.assertTrue(any(expected.lower() in title.lower() for title,_ in found),(query,[title for title,_ in found]))
 def test_simple_mixer_question_bypasses_classification(self):
  self.chat.generate=lambda *args: self.fail('No model classification needed')
  q='How do I select multiple mixer channels?'
  self.assertEqual(self.chat.route(q,[]),q)
  self.assertIsNone(self.chat.route('Hi!',[]))
 def test_recent_workflows_answer_the_task_and_keep_followup_context(self):
  chat=Chat(1,'test',Path(os.environ['ML_HELPER_GUIDE']))
  chat.generate=lambda *args: ''
  for query, source, instruction in [
    ('Can I choose a custom colour on individual Playlist track headers?', 'Color a Playlist track header', 'Color > Custom color...'),
    ("I don't see Custom color in that menu", 'Visibility: Custom track header color command (Playlist)', 'Settings > Visibility > Playlist'),
    ('Can I change the thickness of the fine grid?', 'Playlist grid lines', '1 to 4 pixels'),
    ('Why is it clipping when I adjust the end of the sample in ML Drums?', 'Stop clicks at ML Drums sample edges', 'End Fade'),
    ('What does GR on the ML LA2AA VU needle mean?', 'Read the ML 11766 and ML LA2AA meters', 'GR means gain reduction'),
  ]:
   with self.subTest(question=query):
    reply, sources=chat.answer(query)
    self.assertEqual(sources[0][0],source)
    self.assertIn(instruction,reply)
 def test_long_article_tail_is_searchable(self):
  with tempfile.TemporaryDirectory(dir=os.environ['TEMP']) as directory:
   p=Path(directory)/'guide.md'
   p.write_text('## Test\n### A long article\nKeywords: filler\n'+('Ordinary unrelated introduction. '*250)+'\n\nThe zephyr calibration switch resets the detector to 37 units.\n',encoding='utf-8')
   found=Chat(1,'test',p).sources('zephyr calibration switch')
   self.assertIn('37 units',str(found))
   self.assertLessEqual(sum(len(body) for _,body in found),7600)
 def test_catalog_has_unique_titles_and_working_links(self):
  import re
  s=Path(os.environ['ML_HELPER_GUIDE']).read_text(encoding='utf-8-sig')
  titles=re.findall(r'^### (.+)$',s,re.M)
  self.assertEqual(len(titles),len(set(titles)))
  for links in re.findall(r'^Related: (.+)$',s,re.M):
   for title in links.split(' | '):self.assertIn(title,titles)
 def test_verified_answer_cannot_append_model_inventions(self):
  chat=Chat(1,'test',Path(os.environ['ML_HELPER_GUIDE']))
  source=[('Procedure','First enable the feature.\nThen press the button.')]
  chat.generate=lambda *args:'[2]\nAlso delete the project.'
  reply, used=chat.guide_reply([{'role':'user','content':'How do I use this?'}],source)
  self.assertIn('First enable',reply)
  self.assertIn('Then press',reply)
  self.assertNotIn('delete',reply)
  self.assertEqual(used, source)
  for answer, ids in [('Choose `Invisible Quantum Button`.', ['S1']),
                      ('Press the button 300 times.', ['S1']),
                      ('Press the button.', ['S54'])]:
   chat.generate=lambda *args:json.dumps({'answer':answer,'sources':ids})
   self.assertEqual(chat.guide_reply([],source), (reply, source))
  self.assertIn("couldn't find verified instructions",chat.guide_fallback([]))

 def test_followups_use_actual_model_composition_and_return_cited_passages(self):
  chat=Chat(1,'test',Path(os.environ['ML_HELPER_GUIDE']))
  first='Can I record audio directly in the Playlist?'
  second="I don't see the red record button there."
  replies = iter([
   'Yes. Enable `Playlist record and instrument buttons`, then use the lane record button to arm it.',
   'Check `Settings > Visibility > Playlist`. The usual Playlist uses `Playlist record and instrument buttons`.',
  ])
  def generate(instruction, messages, tokens, temperature, response_format):
   self.assertIn('S1 [',instruction)
   self.assertEqual(response_format['type'], 'json_schema')
   self.assertEqual(messages[0]['content'], first)
   if len(messages) > 1:
    self.assertEqual(messages[-1]['content'], second)
    self.assertIn('Find a missing Playlist recording button', instruction)
   return json.dumps({'answer':next(replies),'sources':['S1']})
  chat.generate=generate
  reply,sources=chat.answer(first)
  self.assertTrue(reply.startswith('Yes. Enable'))
  self.assertEqual([title for title,_ in sources], ['Record audio directly in the Playlist'])
  reply,sources=chat.answer(second)
  self.assertTrue(reply.startswith('Check Settings > Visibility'))
  self.assertEqual([title for title,_ in sources], ['Find a missing Playlist recording button'])

 def test_compound_workflows_retrieve_evidence_for_both_parts(self):
  chat=Chat(1,'test',Path(os.environ['ML_HELPER_GUIDE']))
  question='How do I combine my drum tracks into a bus and how do I export mixer stems?'
  sources=chat.product_sources(question,question)
  self.assertEqual([title for title,_ in sources[:2]],[
   'Route multiple Mixer channels to a bus','Export mixer stems and choose what gets processed'])
  self.assertLessEqual(sum(len(body) for _,body in sources),7600)

 def test_related_article_supplies_a_second_part_of_one_workflow(self):
  with tempfile.TemporaryDirectory(dir=os.environ['TEMP']) as directory:
   path=Path(directory)/'guide.md'
   path.write_text('### Calibrate the zephyr detector\nUse the Zephyr calibration control.\n'
                   'Related: Open the input inspector\n'
                   '### Open the input inspector\nPress the input icon in the header.\n',encoding='utf-8')
   chat=Chat(1,'test',path)
   query='calibrate zephyr detector'
   self.assertEqual([title for title,_ in chat.product_sources(query,query)],
                    ['Calibrate the zephyr detector','Open the input inspector'])

 def test_reported_stock_conversation_uses_correct_guide(self):
  chat=Chat(1,'test',Path(os.environ['ML_HELPER_GUIDE']))
  chat.generate=lambda *args:''
  for question,expected in [
   ('how to i route a track to the mixer?', 'Send to mixer track'),
   ('how do i record a track?', 'Playlist record and instrument buttons'),
   ('can i record directly in the playlist?', 'Yes, you can record audio directly'),
   ('the playlist', 'Yes, you can record audio directly'),
   ('is there a way to attatch the mixer to the playlist?', 'Click Attach to Playlist'),
   ('are you even reading the user guide?', 'User Guide loaded')]:
   with self.subTest(question=question):
    reply,sources=chat.answer(question)
    self.assertIn(expected,reply)
    self.assertNotIn('Insert Multiple Tracks',reply)
    self.assertNotIn('Upload',reply)
    self.assertTrue(reply.endswith(('.', '!', '?', ':')),reply)

 def test_new_chat_and_general_conversation_release_guide_context(self):
  chat=Chat(1,'test',Path(os.environ['ML_HELPER_GUIDE']))
  chat.generate=lambda *args:'CHAT' if args[2]==48 else 'Hello!'
  chat.answer('How do I record a track?')
  self.assertIsNotNone(chat.route('and in the playlist?',chat.history))
  reply,sources=chat.answer('How are you today?')
  self.assertEqual(reply,"I'm good, thanks. How are you?");self.assertEqual(sources,[])
  self.assertEqual(chat.answer('I had a long day.')[0], 'Hello!')
  self.assertIsNone(chat.route('What notes are in a C major chord?',chat.history))
  chat.answer('How do I record a track?');chat.history.clear()
  self.assertIsNone(chat.route('how about that?',[]))

 def test_unsupported_feature_and_other_daw_are_not_invented(self):
  chat=Chat(1,'test',Path(os.environ['ML_HELPER_GUIDE']))
  chat.generate=lambda *args:self.fail('No ungrounded instructions')
  reply,sources=chat.answer('How do I enable quantum teleportation in ML Studio?')
  self.assertIn("couldn't find verified instructions",reply);self.assertEqual(sources,[])
  reply,sources=chat.answer('How do I record a track in FL Studio?')
  self.assertIn("can't verify that other DAW",reply);self.assertEqual(sources,[])

 def test_missing_record_control_fallback_does_not_repeat_the_same_article(self):
  chat=Chat(1,'test',Path(os.environ['ML_HELPER_GUIDE']))
  chat.generate=lambda *args:''
  reply,_=chat.answer('can i record audio directly in the playlist?')
  self.assertIn('off by default',reply)
  reply,_=chat.answer('i dont see a red record button on the playlist')
  self.assertIn('Playlist record and instrument buttons',reply)
  self.assertIn('Settings > Visibility > Playlist',reply)
  self.assertLess(len(reply), 220)
  previous=reply
  reply,sources=chat.answer("I still can't find it")
  self.assertNotEqual(reply,previous)
  self.assertIn("What do you see",reply);self.assertTrue(sources)
  for followup in ["still not showing", "still missing"]:
   with self.subTest(followup=followup):
    reply,sources=chat.answer(followup)
    self.assertTrue(sources or "couldn't find verified" in reply)
    self.assertNotIn('MIDI Note',reply)
    if sources:self.assertIn("What do you see",reply)

 def test_fallback_keeps_the_guide_limitation_and_both_workflow_parts(self):
  chat=Chat(1,'test',Path(os.environ['ML_HELPER_GUIDE']))
  chat.generate=lambda *args:json.dumps({
   'answer':'You cannot move a linear marker after changing tempo.','sources':['S1']})
  reply,sources=chat.answer('Can I move a time-locked marker after changing tempo in the Playlist?')
  self.assertIn('drag the marker to move it',reply)
  self.assertEqual(len(sources),1)
  chat.generate=lambda *args:''
  reply,sources=chat.answer('How do I combine my drum tracks into a bus and how do I export mixer stems?')
  self.assertIn('drum bus',reply)
  self.assertIn('Split mixer tracks',reply)
  self.assertEqual(len(sources),2)

 def test_a_version_specific_workflow_must_keep_its_scope(self):
  chat=Chat(1,'test',Path(os.environ['ML_HELPER_GUIDE']))
  chat.generate=lambda *args:json.dumps({
   'answer':'Open Arranger Setup and select Build song sections.','sources':['S1']})
  reply,sources=chat.answer('How do I build Arranger sections from my own beat and can I edit the notes after?')
  self.assertIn('available in projects saved with the original band arranger',reply)
  self.assertIn('Build song sections',reply)
  self.assertEqual(len(sources),2)
  detailed,sources=chat.answer('Can you give me all the steps?')
  self.assertIn('Double-click a section or choose Edit notes',detailed)

 def test_visibility_registry_lookup_and_topic_changes(self):
  chat=Chat(1,'test',Path(os.environ['ML_HELPER_GUIDE']))
  for q,expected in [
   ('Where is the Mixer hardware output selector?', 'Mixer hardware output selector'),
   ('How do I show the Piano Roll vertical zoom control?', 'Vertical zoom control'),
   ('Where is the Sampler Mixer track menu?', 'Sampler Mixer track menu')]:
   self.assertTrue(any(expected in title for title,_ in chat.sources(q)),q)
  chat.generate=lambda *args:'CHAT' if args[2]==48 else 'Hello!'
  chat.answer('How do I record a track?')
  self.assertEqual(chat.answer('How are you today?')[0],"I'm good, thanks. How are you?")

 def test_every_registered_visibility_label_is_retrievable_without_model(self):
  chat=Chat(1,'test',Path(os.environ['ML_HELPER_GUIDE']))
  chat.generate=lambda *args:self.fail('Known control label escaped to the model')
  self.assertGreater(len(chat.visibility_terms),150)
  for title in chat.visibility_terms:
   label=title.removeprefix('Visibility: ').rsplit(' (',1)[0]
   query='I cannot find '+label
   with self.subTest(label=label):
    search=chat.route(query,[])
    self.assertIsNotNone(search)
    self.assertIn(title,[t for t,_ in chat.sources(search)])

 def test_check_in_and_thanks_keep_the_active_workflow(self):
  chat=Chat(1,'test',Path(os.environ['ML_HELPER_GUIDE']))
  chat.generate=lambda *args: ''
  chat.answer('Can I record audio directly in the Playlist?')
  chat.answer("I don't see the red record button")
  chat.generate=lambda *args:self.fail('A simple check-in should not need an intent model')
  self.assertEqual(chat.answer('Hey Melli, how are you today?'), ("I'm good, thanks. How are you?", []))
  self.assertEqual(chat.answer('Thanks!'), ("You're welcome.", []))
  for query, step in [('I enabled it.', 'right-click'), ('What do I do next?', 'arm'),
                      ('And then?', 'Play')]:
   reply, sources = chat.answer(query)
   self.assertIn(step, reply)
   self.assertLess(len(reply), 150)
   self.assertEqual([title for title,_ in sources], ['Find a missing Playlist recording button'])
   self.assertNotIn('Plugin Picker',reply)

 def test_default_guidance_limits_a_long_draft_and_details_stay_available(self):
  chat=Chat(1,'test',Path(os.environ['ML_HELPER_GUIDE']))
  chat.generate=lambda *args:json.dumps({'answer':
    '1. Select the source Mixer strips with Ctrl-click.\n'
    '2. Click the destination routing arrow.\n'
    '3. Save the project to retain routing.\n'
    '4. Use Undo for a mistaken routing edit.', 'sources':['S1']})
  reply,sources=chat.answer('How do I route multiple mixer channels to a bus?')
  self.assertTrue(reply.startswith('Select the source Mixer strips with Ctrl-click.'))
  self.assertTrue(sources)
  full,_=chat.answer('Give me all the steps.')
  self.assertIn('Use Undo',full)

 def test_troubleshooting_advances_across_observed_meter_states(self):
  chat=Chat(1,'test',Path(os.environ['ML_HELPER_GUIDE']))
  chat.generate=lambda *args: self.fail('The observed meter states have documented branches')
  for query, answer in [
   ('My song is playing but I hear nothing.', 'Which of those meters moves?'),
   ('The Mixer insert meter moves but the Master meter is flat.', 'trace the audible output'),
   ('Master is moving now, but my headphones are still silent.', 'Settings > Audio'),
  ]:
   with self.subTest(question=query):
    reply, sources=chat.answer(query)
    self.assertIn(answer,reply)
    self.assertEqual([title for title,_ in sources],['Trace silent playback through the Mixer'])
  self.assertNotIn('trace the audible output',reply)

 def test_recording_and_playback_diagnose_the_reported_result(self):
  chat=Chat(1,'test',Path(os.environ['ML_HELPER_GUIDE']))
  chat.generate=lambda *args:''
  for query, text, title in [
   ('Export sounds fine but playback crackles in this project. The playhead keeps moving.',
    'raise the audio buffer', 'Separate audio dropouts from display stalls'),
   ('I can hear my microphone from the interface but the Mixer input meter is dead.',
    'Select the intended mono input', 'Troubleshoot a recording input with no meter activity'),
   ('I picked the correct mono input and the meter is moving now. The take only recorded notes last time.',
    "right-click the Playlist lane's record button", 'Troubleshoot recording notes instead of microphone audio'),
  ]:
   with self.subTest(question=query):
    reply, sources=chat.answer(query)
    self.assertIn(text,reply)
    self.assertEqual(sources[0][0],title)

 def test_compound_requires_evidence_per_task_and_can_answer_partially(self):
  chat=Chat(1,'test',Path(os.environ['ML_HELPER_GUIDE']))
  chat.generate=lambda *args:json.dumps({'answer':'Select the source Mixer strips with Ctrl-click.',
                                        'sources':['S1']})
  reply, sources=chat.answer('How do I combine my drum tracks into a bus? How do I export mixer stems?')
  self.assertIn('Split mixer tracks',reply)
  self.assertEqual(len(sources),2)
  reply, sources=chat.answer('How do I export mixer stems and how do I enable quantum teleportation in ML Studio?')
  self.assertIn('Split mixer tracks',reply)
  self.assertIn("couldn't verify this part",reply)
  self.assertEqual([title for title,_ in sources],['Export mixer stems and choose what gets processed'])

 def test_walkthrough_instruction_does_not_change_the_workflow(self):
  chat=Chat(1,'test',Path(os.environ['ML_HELPER_GUIDE']))
  chat.generate=lambda *args: ''
  reply, sources=chat.answer('Walk me through recording audio in the Playlist one step at a time.')
  self.assertIn('Playlist record and instrument buttons',reply)
  self.assertEqual([title for title,_ in sources],['Record audio directly in the Playlist'])
  reply, sources=chat.answer('What do I do next?')
  self.assertIn('normal source lane',reply)
  reply, _=chat.answer('And then?')
  self.assertIn('right-click',reply)
  self.assertIn('select your audio input',reply)

 def test_project_recovery_export_cutoff_and_named_controls(self):
  chat=Chat(1,'test',Path(os.environ['ML_HELPER_GUIDE']))
  chat.generate=lambda *args: ''
  for query, answer, title in [
   ('In ML Studio, when should I use Comp takes versus Stack recordings for my vocal doubles?',
    'every pass to play together', 'Choose between Comp takes and Stack recordings'),
   ('ML Studio hangs opening my project at an external plug-in. Is there a way to get it open without losing my work?',
    'Open projects with external plug-ins disabled', 'Open a project that stalls or crashes while loading'),
   ('The song plays normally but the rendered file ends early. What should I check?',
    'Whole versus Selection', 'Troubleshoot export range, silence and missing stems'),
   ('How do I find the Piano Roll vertical zoom? There’s no button in my layout.',
    'Settings > Visibility > Piano Roll > Vertical zoom control', 'Visibility: Vertical zoom control (Piano Roll)'),
  ]:
   with self.subTest(question=query):
    reply, sources=chat.answer(query)
    self.assertIn(answer,reply)
    self.assertEqual(sources[0][0],title)
  self.assertEqual(chat.answer('I found it. Thanks!'), ("You're welcome.", []))

 def test_long_report_and_explicit_new_topic(self):
  chat=Chat(1,'test',Path(os.environ['ML_HELPER_GUIDE']))
  chat.generate=lambda *args: self.fail('These prompts should not need model inference')
  reply, _=chat.answer('My song is playing but I hear nothing. ' + 'I checked the setup. '*36)
  self.assertIn('Which of those meters moves?',reply)
  reply, sources=chat.answer('Unrelated: can you suggest four chords in D minor?')
  self.assertIn('Dm → Bb → F → C',reply)
  self.assertFalse(sources)
  self.assertFalse(chat.guide_context)

if __name__=='__main__': unittest.main(verbosity=2)
