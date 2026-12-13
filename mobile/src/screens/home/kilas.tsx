// Beranda's way in to Kilas, the semester recap (`home.kilas`): one card under the services, there only in the last
// weeks of a Term (src/core/recap-season.ts: from the last week of lectures until the next Term starts, by ITB's
// calendar) and only for a Student with something to tell (src/core/recap-story.ts). The rest of the year it isn't
// drawn and costs nothing: the season is asked first, and the story is worked out only inside it.
import { router } from "expo-router";
import { View } from "react-native";
import { useT } from "../../../../src/app/i18n";
import { useRecapInSeason, useRecapStory } from "../../../../src/app/recap";
import { Panel } from "../../ui/group";
import { IconTile, useToneTile } from "../../ui/icon-tile";
import { Icons } from "../../ui/icons";
import { RowChevron } from "../../ui/row-end";
import { Text } from "../../ui/text";
import { space, useTheme } from "../../ui/theme";

export function KilasCard() {
  return useRecapInSeason() ? <InSeason /> : null;
}

/** One card, one target: the whole of it opens the story. */
function InSeason() {
  const t = useT();
  const v = useTheme().v4;
  const tile = useToneTile()("brand");
  const told = useRecapStory();
  if (told.kind !== "story") return null;
  return (
    <Panel
      tint={tile.tint}
      onPress={() => router.push("/recap")}
      testID="home.kilas"
      accessibilityRole="button"
      accessibilityLabel={`${t("mobile.recap.card")}, ${t("mobile.recap.cardMeta")}`}
      style={{
        marginTop: space[4],
        flexDirection: "row",
        alignItems: "center",
        gap: space[3],
        paddingVertical: space[3],
        paddingLeft: space[3],
        paddingRight: space[4],
      }}
    >
      <IconTile>
        <Icons.Star size={24} weight="fill" color={tile.ink} />
      </IconTile>
      <View style={{ flex: 1, minWidth: 0 }}>
        <Text size="titleMedium" weight="semibold" numberOfLines={1} style={{ color: v.fg }}>
          {t("mobile.recap.card")}
        </Text>
        <Text size="bodyMedium" numberOfLines={1} style={{ color: v.fg2 }}>
          {t("mobile.recap.cardMeta")}
        </Text>
      </View>
      <RowChevron />
    </Panel>
  );
}
