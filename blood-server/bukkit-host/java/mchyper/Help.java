package mchyper;

import java.util.ArrayList;
import java.util.Collection;
import java.util.List;
import java.util.TreeMap;
import org.bukkit.help.HelpMap;
import org.bukkit.help.HelpTopic;
import org.bukkit.help.HelpTopicFactory;

/** The help topics plugins register. Nothing prints them: {@code /help} is the server's own. */
public final class Help implements HelpMap {
    private final TreeMap<String, HelpTopic> topics = new TreeMap<>(String.CASE_INSENSITIVE_ORDER);

    public HelpTopic getHelpTopic(String name) { return topics.get(name); }
    public Collection<HelpTopic> getHelpTopics() { return new ArrayList<>(topics.values()); }
    public void addTopic(HelpTopic topic) { topics.putIfAbsent(topic.getName(), topic); }
    public void clear() { topics.clear(); }
    public void registerHelpTopicFactory(Class<?> commandClass, HelpTopicFactory<?> factory) { }
    public List<String> getIgnoredPlugins() { return List.of(); }
}
