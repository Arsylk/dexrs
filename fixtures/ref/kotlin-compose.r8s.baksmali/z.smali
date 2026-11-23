.class public final synthetic Lz;
.super Ljava/lang/Object;
.source "r8-map-id-cfa12b1cfa6a89a702474cfdabc2d0b684279175217082a2835bd280ff9faaa4"

# interfaces
.implements Lu1;


# instance fields
.field public final synthetic a:B


# direct methods
.method public synthetic constructor <init>(B)V
    .registers 2

    .line 1
    iput-byte p1, p0, Lz;->a:B

    .line 2
    .line 3
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 4
    .line 5
    .line 6
    return-void
.end method


# virtual methods
.method public final f(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 7

    .line 1
    iget-byte p0, p0, Lz;->a:B

    .line 2
    .line 3
    const/4 v0, 0x6

    .line 4
    const/4 v1, 0x0

    .line 5
    const/4 v2, 0x2

    .line 6
    const/4 v3, 0x3

    .line 7
    packed-switch p0, :pswitch_data_0

    .line 8
    .line 9
    .line 10
    check-cast p1, Lg1;

    .line 11
    .line 12
    check-cast p2, Lf1;

    .line 13
    .line 14
    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 15
    .line 16
    .line 17
    invoke-interface {p2}, Lf1;->getKey()Ld1;

    .line 18
    .line 19
    .line 20
    move-result-object p0

    .line 21
    invoke-interface {p1, p0}, Lg1;->b(Ld1;)Lg1;

    .line 22
    .line 23
    .line 24
    move-result-object p0

    .line 25
    sget-object p1, Lm1;->a:Lm1;

    .line 26
    .line 27
    if-eq p0, p1, :cond_2

    .line 28
    .line 29
    sget-object v0, Ld1;->b:Ld1;

    .line 30
    .line 31
    invoke-interface {p0, v0}, Lg1;->a(Ld1;)Lf1;

    .line 32
    .line 33
    .line 34
    move-result-object v1

    .line 35
    check-cast v1, Le1;

    .line 36
    .line 37
    if-nez v1, :cond_0

    .line 38
    .line 39
    new-instance p1, La0;

    .line 40
    .line 41
    invoke-direct {p1, p2, p0}, La0;-><init>(Lf1;Lg1;)V

    .line 42
    .line 43
    .line 44
    :goto_0
    move-object p2, p1

    .line 45
    goto :goto_1

    .line 46
    :cond_0
    invoke-interface {p0, v0}, Lg1;->b(Ld1;)Lg1;

    .line 47
    .line 48
    .line 49
    move-result-object p0

    .line 50
    if-ne p0, p1, :cond_1

    .line 51
    .line 52
    new-instance p0, La0;

    .line 53
    .line 54
    invoke-direct {p0, v1, p2}, La0;-><init>(Lf1;Lg1;)V

    .line 55
    .line 56
    .line 57
    move-object p2, p0

    .line 58
    goto :goto_1

    .line 59
    :cond_1
    new-instance p1, La0;

    .line 60
    .line 61
    new-instance v0, La0;

    .line 62
    .line 63
    invoke-direct {v0, p2, p0}, La0;-><init>(Lf1;Lg1;)V

    .line 64
    .line 65
    .line 66
    invoke-direct {p1, v1, v0}, La0;-><init>(Lf1;Lg1;)V

    .line 67
    .line 68
    .line 69
    goto :goto_0

    .line 70
    :cond_2
    :goto_1
    return-object p2

    .line 71
    :pswitch_0
    check-cast p1, Lu0;

    .line 72
    .line 73
    check-cast p2, Ljava/lang/Integer;

    .line 74
    .line 75
    invoke-virtual {p2}, Ljava/lang/Integer;->intValue()I

    .line 76
    .line 77
    .line 78
    move-result p0

    .line 79
    and-int/2addr p0, v3

    .line 80
    if-ne p0, v2, :cond_3

    .line 81
    .line 82
    move-object p0, p1

    .line 83
    check-cast p0, Lx0;

    .line 84
    .line 85
    invoke-virtual {p0}, Lx0;->p()Z

    .line 86
    .line 87
    .line 88
    move-result p2

    .line 89
    if-eqz p2, :cond_3

    .line 90
    .line 91
    invoke-virtual {p0}, Lx0;->w()V

    .line 92
    .line 93
    .line 94
    goto :goto_2

    .line 95
    :cond_3
    new-instance p0, Lg7;

    .line 96
    .line 97
    const-string p2, "t"

    .line 98
    .line 99
    invoke-direct {p0, v3, p2}, Lg7;-><init>(ILjava/lang/String;)V

    .line 100
    .line 101
    .line 102
    new-instance p2, Lp2;

    .line 103
    .line 104
    const/4 v0, 0x1

    .line 105
    const-string v3, "one"

    .line 106
    .line 107
    invoke-direct {p2, v0, v3}, Lp2;-><init>(ILjava/lang/String;)V

    .line 108
    .line 109
    .line 110
    new-instance v0, Lp2;

    .line 111
    .line 112
    const-string v3, "two"

    .line 113
    .line 114
    invoke-direct {v0, v2, v3}, Lp2;-><init>(ILjava/lang/String;)V

    .line 115
    .line 116
    .line 117
    filled-new-array {p2, v0}, [Lp2;

    .line 118
    .line 119
    .line 120
    move-result-object p2

    .line 121
    invoke-static {p2}, Ljava/util/Arrays;->asList([Ljava/lang/Object;)Ljava/util/List;

    .line 122
    .line 123
    .line 124
    move-result-object p2

    .line 125
    invoke-virtual {p2}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 126
    .line 127
    .line 128
    invoke-static {p0, p2, p1, v1}, Lfx/kotlin/compose/ComposeKt;->App(Lg7;Ljava/util/List;Lu0;I)V

    .line 129
    .line 130
    .line 131
    :goto_2
    sget-object p0, Ld1;->k:Ld1;

    .line 132
    .line 133
    return-object p0

    .line 134
    :pswitch_1
    check-cast p1, Lu0;

    .line 135
    .line 136
    check-cast p2, Ljava/lang/Integer;

    .line 137
    .line 138
    invoke-virtual {p2}, Ljava/lang/Integer;->intValue()I

    .line 139
    .line 140
    .line 141
    move-result p0

    .line 142
    and-int/2addr p0, v3

    .line 143
    if-ne p0, v2, :cond_4

    .line 144
    .line 145
    move-object p0, p1

    .line 146
    check-cast p0, Lx0;

    .line 147
    .line 148
    invoke-virtual {p0}, Lx0;->p()Z

    .line 149
    .line 150
    .line 151
    move-result p2

    .line 152
    if-eqz p2, :cond_4

    .line 153
    .line 154
    invoke-virtual {p0}, Lx0;->w()V

    .line 155
    .line 156
    .line 157
    goto :goto_3

    .line 158
    :cond_4
    new-instance p0, Lg7;

    .line 159
    .line 160
    const-string p2, "light"

    .line 161
    .line 162
    invoke-direct {p0, v2, p2}, Lg7;-><init>(ILjava/lang/String;)V

    .line 163
    .line 164
    .line 165
    new-instance p2, Lp2;

    .line 166
    .line 167
    const/16 v0, 0x9

    .line 168
    .line 169
    const-string v2, "nine"

    .line 170
    .line 171
    invoke-direct {p2, v0, v2}, Lp2;-><init>(ILjava/lang/String;)V

    .line 172
    .line 173
    .line 174
    invoke-static {p2}, Ljava/util/Collections;->singletonList(Ljava/lang/Object;)Ljava/util/List;

    .line 175
    .line 176
    .line 177
    move-result-object p2

    .line 178
    invoke-virtual {p2}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 179
    .line 180
    .line 181
    invoke-static {p0, p2, p1, v1}, Lfx/kotlin/compose/ComposeKt;->App(Lg7;Ljava/util/List;Lu0;I)V

    .line 182
    .line 183
    .line 184
    :goto_3
    sget-object p0, Ld1;->k:Ld1;

    .line 185
    .line 186
    return-object p0

    .line 187
    :pswitch_2
    check-cast p1, Lu0;

    .line 188
    .line 189
    check-cast p2, Ljava/lang/Integer;

    .line 190
    .line 191
    invoke-virtual {p2}, Ljava/lang/Integer;->intValue()I

    .line 192
    .line 193
    .line 194
    move-result p0

    .line 195
    and-int/2addr p0, v3

    .line 196
    if-ne p0, v2, :cond_5

    .line 197
    .line 198
    move-object p0, p1

    .line 199
    check-cast p0, Lx0;

    .line 200
    .line 201
    invoke-virtual {p0}, Lx0;->p()Z

    .line 202
    .line 203
    .line 204
    move-result p2

    .line 205
    if-eqz p2, :cond_5

    .line 206
    .line 207
    invoke-virtual {p0}, Lx0;->w()V

    .line 208
    .line 209
    .line 210
    goto :goto_4

    .line 211
    :cond_5
    const-string p0, "second singleton"

    .line 212
    .line 213
    invoke-static {p0, p1, v0}, Lfx/kotlin/compose/ComposeKt;->Text(Ljava/lang/String;Lu0;I)V

    .line 214
    .line 215
    .line 216
    :goto_4
    sget-object p0, Ld1;->k:Ld1;

    .line 217
    .line 218
    return-object p0

    .line 219
    :pswitch_3
    check-cast p1, Lu0;

    .line 220
    .line 221
    check-cast p2, Ljava/lang/Integer;

    .line 222
    .line 223
    invoke-virtual {p2}, Ljava/lang/Integer;->intValue()I

    .line 224
    .line 225
    .line 226
    move-result p0

    .line 227
    and-int/2addr p0, v3

    .line 228
    if-ne p0, v2, :cond_6

    .line 229
    .line 230
    move-object p0, p1

    .line 231
    check-cast p0, Lx0;

    .line 232
    .line 233
    invoke-virtual {p0}, Lx0;->p()Z

    .line 234
    .line 235
    .line 236
    move-result p2

    .line 237
    if-eqz p2, :cond_6

    .line 238
    .line 239
    invoke-virtual {p0}, Lx0;->w()V

    .line 240
    .line 241
    .line 242
    goto :goto_5

    .line 243
    :cond_6
    const-string p0, "first singleton"

    .line 244
    .line 245
    invoke-static {p0, p1, v0}, Lfx/kotlin/compose/ComposeKt;->Text(Ljava/lang/String;Lu0;I)V

    .line 246
    .line 247
    .line 248
    :goto_5
    sget-object p0, Ld1;->k:Ld1;

    .line 249
    .line 250
    return-object p0

    .line 251
    :pswitch_4
    check-cast p1, Ljava/lang/String;

    .line 252
    .line 253
    check-cast p2, Lf1;

    .line 254
    .line 255
    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 256
    .line 257
    .line 258
    invoke-virtual {p1}, Ljava/lang/String;->length()I

    .line 259
    .line 260
    .line 261
    move-result p0

    .line 262
    if-nez p0, :cond_7

    .line 263
    .line 264
    invoke-virtual {p2}, Ljava/lang/Object;->toString()Ljava/lang/String;

    .line 265
    .line 266
    .line 267
    move-result-object p0

    .line 268
    goto :goto_6

    .line 269
    :cond_7
    new-instance p0, Ljava/lang/StringBuilder;

    .line 270
    .line 271
    invoke-direct {p0, p1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 272
    .line 273
    .line 274
    const-string p1, ", "

    .line 275
    .line 276
    invoke-virtual {p0, p1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 277
    .line 278
    .line 279
    invoke-virtual {p0, p2}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 280
    .line 281
    .line 282
    invoke-virtual {p0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 283
    .line 284
    .line 285
    move-result-object p0

    .line 286
    :goto_6
    return-object p0

    .line 287
    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_4
        :pswitch_3
        :pswitch_2
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method
