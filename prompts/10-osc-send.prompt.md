
【目的】
加一个osc发送消息的功能。

【design】
整体design要求如下：
 - 目前是4 card布局，在左下的osc card的右上debug send osc param button左边加一个send osc message的button，点击这个button后会打开消息配置的弹窗，里面可以配置发送osc消息的内容。
 - send osc message button和弹窗内容，整体参考debug send osc param的，button需要是一个合适match场景的icon，这个button hover上去之后会有提示消息说这是干啥的，文案【同步发送聊天文本】，意思是这个配置打开了就可以在上报的时候发送osc消息，到玩家的游戏内聊天窗口里，变成text message展示在头上，也就是chat message。
 - 打开弹窗后，弹出一个和debug send osc param一样大的dialog就行，确保：
    - 有背景shadow，和debug send osc param一样。
    - 点击shadow，或者点击【关闭】按钮，或者按esc，都可以马上关闭dialog，和debug send osc param一样。
    - UI要求：
      - 弹窗里标题【配置游戏内聊天消息】，第二行说明文本【启用后，在上报心率时，会同步将如下文本发送到游戏内聊天消息。】
      - 第二行说明文本之后，第一行是switch开关，配置是否开启，第二行就是一个大号的多行输入文本，可以配置发送消息的文本内容。
      - 默认状态switch开关不打开，也就是不发送聊天消息，switch开关不打开时，第二行配置的文本输入框需要disabled状态不可以输入和交互，但能看到上次留存的内容，如果用户第一次使用，默认这里的template文本是：
        ♡ {{bpm}}
      - 模板文本里，设计一个参数自动替换机制，在真正发送到游戏osc的时候，会replace掉里面的变量，{{bpm}}会替换为心率真实数值。
      - 正确的提交流程时：用户打开dialog，然后打开switch，然后使用默认template或者自己修改template文本，之后点击保存，dialog关闭，才算真正启用消息发送，如果用户在编辑dialog的时候关掉了dialog，算cancel，内容不应该save，举个例子，switch开关打开了，template也改了，但没有点dialog的【保存】，直接esc关了dialog，之前开启的switch和template改的内容都算白费，下次点send osc message button打开这个dialog，还是switch关闭，template上次的样子，也就是说【保存】才是唯一save依据，否则改动无效。
      - template文本不能为空，如果为空，【保存】按钮不能点击，会有红色消息在template下面提示不可以为空，注意这个消息要和footer button在一行上，左边是提示消息，右边是【取消】【保存】按钮，这样不会发生提示消息出现到输入框下方产生layout shift。
    - 当用户【保存】后，是否switch开启消息发送我们就知道了，如果用户开启了switch，那么就代表发送消息功能处于启用状态，要把这个status以颜色的形式体现在osc card的send osc message button上，这个button会变成绿色，此时hover上去会提示文案【已启用聊天文本发送，上报时生效】，如果用户关了这个功能，就还是默认原来的文案，默认的button颜色和状态。
    - 注意：开启了switch不是说要发送osc消息了，用户只有点了上报才会开始发送osc消息，发送游戏内chat message的闸门还是心率上报按钮。

【tech】
技术要求：
 - 做好文案i18n
 - template配置采用第三方库的模板引擎，不要自己replace容易出错，当心率没有数据或者为0时，会直接skip掉文本发送，也就是不会出现发送了chat message但bpm为0的情况，因为这样看起来很奇怪，为0的时候一律不发送chat message，不为0时立即恢复发送。
 - template输入框要有length限制，去调查vrchat聊天文本最长的长度支持多少，然后限制这里的max length，不能输入超出限制，多行文本输入框右下角要显示当前的输入量，比如0/100这样的。
 - template的文本和switch开关状态作为配置永久保存，下次直接打开还是复用上次本地配置的。
 - template输入框要采用最佳实践的第三方库做变量高亮，也就是只有支持的变量才会高亮，高亮是指{{bpm}}这样的会高亮起来，如果输入了不支持的变量，比如{{bpn}}，会红色高亮以代表错误的变量。
 - template输入框的高亮功能可能在第一次打开时发生大量计算和绘制导致界面卡住，考虑好这里的性能问题，提前预热或者做performance改善，做到打开dialog就已经是高亮work的。
 - 用户开启上报心率时，会发送心率到指定的path去，也会以同样的间隔发送osc chat message，是发一个osc消息，最后会体现到vrchat的chat message上，发送方法参考 /Users/sakina/Documents/code/fz6m/heartio/app-rust/src 里的osc发送消息代码，该用第三方库就用第三方库。
 - 注意边界，用户停止上报，立即不再发送聊天消息到osc，心率为0或者没连设备等无效数据情况，skip掉发送，不会发送奇怪的0。
