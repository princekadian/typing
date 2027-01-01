# How the numbers work

## Metrics

A word is five characters. Time runs from the first key press (or the end of the countdown) to the
end, without pauses.

| Metric | Definition |
|---|---|
| WPM | Characters that match the text at the end / 5 / minutes |
| Raw WPM | All typed characters / 5 / minutes. Backspace does not count |
| Accuracy | Correct key presses / all character key presses. Fixing a mistake does not raise it |
| Final accuracy | Matching characters / reached characters plus extras |
| First-attempt accuracy | Positions that were right at the first try |
| Consistency | 100 × (1 − variation of raw speed between two-second windows). Needs 10 seconds |
| Burst | Best raw speed within any 5 seconds |
| Interval | Time between two consecutive character key presses. Above 2 seconds it counts as a pause and is ignored |
| Speed change, late vs early | Last third against first third. Needs a minute |

Spaces are characters. Skipping the rest of a word with Space counts as one wrong key press and as
missing characters.

**Records** belong to one combination of text, length, language and rules. A session counts for
records and averages when it was finished, was not paused, used no paste or cursor keys, lasted 10
seconds and reached 80% accuracy. Drills and unsaved texts never count.

## Error patterns

Each uninterrupted stretch inside a word is aligned with the text by the smallest number of
insertions, omissions, replacements and swaps of neighbours. A dropped letter therefore counts as one
omission, not as a series of wrong letters. Replacements are then sorted into neighbouring key,
capitalization, Shift, punctuation, number row and other.

## Key statistics

For each character, physical key, pair and triple of characters:

- **Lifetime totals:** attempts, errors, corrections, intervals.
- **Recent figures:** the same, where an observation loses half its weight after 150 newer ones.

An interval counts only when both characters were right at the first try, so that hesitation after a
mistake does not make a key look slow.

Statistics belong to the character that was due. The finger statistics use the assignment in the
settings. They are an estimate, because no keyboard reports which finger pressed a key.

## Weakness score

For a token with `n` attempts, compared with your own averages:

```
error, correction  = rate mixed with 12 imaginary observations at your average rate
blend              = 70% recent + 30% lifetime         (setting: weight of old sessions)
confidence         = n / (n + 20)                      (setting: attempts needed)
slowdown           = interval / your average interval − 1

score = 100 × confidence × sensitivity × (
          0.45 × error / 15%
        + 0.25 × slowdown / 80%      × timing confidence
        + 0.12 × correction / 12%
        + 0.08 × extra variation / 50 points × timing confidence
        + 0.10 × recent worsening / 5 points )
```

Each fraction is limited to 0…1. A token is **weak** from a score of 20 if it also has enough
attempts and at least one of these reasons:

- *Mistyped:* the lower end of the 90% Wilson interval of its error rate is above your average and
  above 2%.
- *Slow:* more than 25% slower than your average.
- *Often corrected:* the lower end of the correction rate is above 1.5 times your average.
- *Inconsistent:* its intervals vary more than 1.4 times your average.

A token that had over 5% errors in its lifetime and now has less than half of that is **mastered**.
With too few attempts the application says so and draws no conclusion.

## Adaptive training

1. Up to four weak characters, four pairs and two triples are chosen by score. A token loses priority
   for each recent adaptive session that already used it.
2. Solid and mastered tokens fill the consolidation part. Mastered ones return after a while.
3. Words that contain the tokens are mixed with general words: 50/30/20 balanced, 70/20/10 intensive,
   30/30/40 general, or your own split. Rare combinations use the larger dictionary, and readable
   invented words if no real one exists.
4. Without clear weaknesses, the letters with the fewest observations are practised.

**Difficulty** has ten levels that add rarer words, capitals, punctuation, numbers, symbols and time.
It rises after several sessions in a row above the required accuracy, falls after repeated results 4
points below it, and moves one level at a time. Speed never raises it. It can be fixed by hand.

**The daily plan** splits the time 2 : 4 : 3 : 3 : 2 : 1 into warm-up, weak keys, weak combinations,
accuracy, speed and cool-down, adjusted to your goals and data.

**The recommendation** on the dashboard takes the first that applies: no data, so assess; accuracy
more than 2 points below target, so slow down; weak tokens, so train them; consistency below 70%, so
follow the pace marker; otherwise short bursts.
