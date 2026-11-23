.class public final Lfx/kotlin/delegation/DelegationKt;
.super Ljava/lang/Object;
.source "r8-map-id-0c249c5cb9f8ab57c4a7d70220ea087446005bd4f68c230235eff18a078d4a9e"


# annotations
.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u00000\n\u0002\u0008\u0002\n\u0002\u0018\u0002\n\u0002\u0010\u0000\n\u0002\u0008\u0002\n\u0002\u0010\u0008\n\u0002\u0008\u0002\n\u0002\u0010\u000e\n\u0002\u0008\u0002\n\u0002\u0010\u0002\n\u0002\u0008\u0002\n\u0002\u0010 \n\u0002\u0008\u0007\u001a)\u0010\u0004\u001a\u0010\u0012\u0006\u0012\u0004\u0018\u00010\u0003\u0012\u0004\u0012\u00028\u00000\u0002\"\u0004\u0008\u0000\u0010\u00002\u0006\u0010\u0001\u001a\u00028\u0000\u00a2\u0006\u0004\u0008\u0004\u0010\u0005\u001a\r\u0010\u0007\u001a\u00020\u0006\u00a2\u0006\u0004\u0008\u0007\u0010\u0008\u001a\r\u0010\n\u001a\u00020\t\u00a2\u0006\u0004\u0008\n\u0010\u000b\u001a\r\u0010\r\u001a\u00020\u000c\u00a2\u0006\u0004\u0008\r\u0010\u000e\"!\u0010\u0014\u001a\u0008\u0012\u0004\u0012\u00020\u00060\u000f8FX\u0086\u0084\u0002\u00a2\u0006\u000c\n\u0004\u0008\u0010\u0010\u0011\u001a\u0004\u0008\u0012\u0010\u0013\u00b2\u0006\u000c\u0010\u0015\u001a\u00020\u00068\nX\u008a\u0084\u0002\u00b2\u0006\u000e\u0010\u0016\u001a\u00020\u00068\n@\nX\u008a\u008e\u0002"
    }
    d2 = {
        "T",
        "v",
        "Ls0;",
        "",
        "constant",
        "(Ljava/lang/Object;)Ls0;",
        "",
        "localDelegate",
        "()I",
        "",
        "useAll",
        "()Ljava/lang/String;",
        "",
        "main",
        "()V",
        "",
        "b",
        "Ljava/lang/Object;",
        "getTopLazy",
        "()Ljava/util/List;",
        "topLazy",
        "lazyLocal",
        "observedLocal"
    }
    k = 0x2
    mv = {
        0x2,
        0x4,
        0x0
    }
    xi = 0x30
.end annotation


# static fields
.field public static final synthetic a:[Lg0;

.field public static final b:Lv0;


# direct methods
.method static constructor <clinit>()V
    .registers 5

    .line 1
    new-instance v0, Lj0;

    .line 2
    .line 3
    const-class v1, Lfx/kotlin/delegation/DelegationKt;

    .line 4
    .line 5
    const-string v2, "observedLocal"

    .line 6
    .line 7
    const-string v3, "<v#1>"

    .line 8
    .line 9
    const/4 v4, 0x1

    .line 10
    invoke-direct {v0, v1, v2, v3, v4}, Lr0;-><init>(Ljava/lang/Class;Ljava/lang/String;Ljava/lang/String;I)V

    .line 11
    .line 12
    .line 13
    new-array v1, v4, [Lg0;

    .line 14
    .line 15
    const/4 v2, 0x0

    .line 16
    aput-object v0, v1, v2

    .line 17
    .line 18
    sput-object v1, Lfx/kotlin/delegation/DelegationKt;->a:[Lg0;

    .line 19
    .line 20
    new-instance v0, Lc;

    .line 21
    .line 22
    const/4 v1, 0x3

    .line 23
    invoke-direct {v0, v1}, Lc;-><init>(B)V

    .line 24
    .line 25
    .line 26
    new-instance v1, Lv0;

    .line 27
    .line 28
    invoke-direct {v1, v0}, Lv0;-><init>(Lh;)V

    .line 29
    .line 30
    .line 31
    sput-object v1, Lfx/kotlin/delegation/DelegationKt;->b:Lv0;

    .line 32
    .line 33
    return-void
.end method

.method public static final constant(Ljava/lang/Object;)Ls0;
    .registers 2
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "<T:",
            "Ljava/lang/Object;",
            ">(TT;)",
            "Ls0;"
        }
    .end annotation

    .line 1
    new-instance v0, Lg;

    .line 2
    .line 3
    invoke-direct {v0, p0}, Lg;-><init>(Ljava/lang/Object;)V

    .line 4
    .line 5
    .line 6
    return-object v0
.end method

.method public static final getTopLazy()Ljava/util/List;
    .registers 1
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()",
            "Ljava/util/List<",
            "Ljava/lang/Integer;",
            ">;"
        }
    .end annotation

    .line 1
    sget-object v0, Lfx/kotlin/delegation/DelegationKt;->b:Lv0;

    .line 2
    .line 3
    invoke-virtual {v0}, Lv0;->a()Ljava/lang/Object;

    .line 4
    .line 5
    .line 6
    move-result-object v0

    .line 7
    check-cast v0, Ljava/util/List;

    .line 8
    .line 9
    return-object v0
.end method

.method public static final localDelegate()I
    .registers 4

    .line 1
    new-instance v0, Lc;

    .line 2
    .line 3
    const/4 v1, 0x2

    .line 4
    invoke-direct {v0, v1}, Lc;-><init>(B)V

    .line 5
    .line 6
    .line 7
    new-instance v1, Lv0;

    .line 8
    .line 9
    invoke-direct {v1, v0}, Lv0;-><init>(Lh;)V

    .line 10
    .line 11
    .line 12
    invoke-virtual {v1}, Lv0;->a()Ljava/lang/Object;

    .line 13
    .line 14
    .line 15
    move-result-object v0

    .line 16
    check-cast v0, Ljava/lang/Number;

    .line 17
    .line 18
    invoke-virtual {v0}, Ljava/lang/Number;->intValue()I

    .line 19
    .line 20
    .line 21
    move-result v0

    .line 22
    add-int/lit8 v0, v0, 0x1

    .line 23
    .line 24
    sget-object v1, Lfx/kotlin/delegation/DelegationKt;->a:[Lg0;

    .line 25
    .line 26
    const/4 v2, 0x0

    .line 27
    aget-object v3, v1, v2

    .line 28
    .line 29
    invoke-virtual {v3}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 30
    .line 31
    .line 32
    aget-object v1, v1, v2

    .line 33
    .line 34
    invoke-virtual {v1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 35
    .line 36
    .line 37
    return v0
.end method

.method public static final main()V
    .registers 2

    .line 1
    invoke-static {}, Lfx/kotlin/delegation/DelegationKt;->useAll()Ljava/lang/String;

    .line 2
    .line 3
    .line 4
    move-result-object v0

    .line 5
    sget-object v1, Ljava/lang/System;->out:Ljava/io/PrintStream;

    .line 6
    .line 7
    invoke-virtual {v1, v0}, Ljava/io/PrintStream;->println(Ljava/lang/Object;)V

    .line 8
    .line 9
    .line 10
    return-void
.end method

.method public static synthetic main([Ljava/lang/String;)V
    .registers 1

    .line 11
    invoke-static {}, Lfx/kotlin/delegation/DelegationKt;->main()V

    return-void
.end method

.method public static final useAll()Ljava/lang/String;
    .registers 16

    .line 1
    new-instance v0, Ljava/util/HashMap;

    .line 2
    .line 3
    invoke-direct {v0}, Ljava/util/HashMap;-><init>()V

    .line 4
    .line 5
    .line 6
    const/4 v1, 0x1

    .line 7
    invoke-static {v1}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    .line 8
    .line 9
    .line 10
    move-result-object v2

    .line 11
    const-string v3, "a"

    .line 12
    .line 13
    invoke-virtual {v0, v3, v2}, Ljava/util/HashMap;->put(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;

    .line 14
    .line 15
    .line 16
    const/4 v2, 0x2

    .line 17
    invoke-static {v2}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    .line 18
    .line 19
    .line 20
    move-result-object v4

    .line 21
    const-string v5, "b"

    .line 22
    .line 23
    invoke-virtual {v0, v5, v4}, Ljava/util/HashMap;->put(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;

    .line 24
    .line 25
    .line 26
    new-instance v5, Lf;

    .line 27
    .line 28
    new-instance v6, Lp0;

    .line 29
    .line 30
    const-string v7, "name"

    .line 31
    .line 32
    const-string v8, "svc"

    .line 33
    .line 34
    invoke-direct {v6, v7, v8}, Lp0;-><init>(Ljava/io/Serializable;Ljava/lang/Object;)V

    .line 35
    .line 36
    .line 37
    const/16 v7, 0x1f90

    .line 38
    .line 39
    invoke-static {v7}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    .line 40
    .line 41
    .line 42
    move-result-object v7

    .line 43
    new-instance v8, Lp0;

    .line 44
    .line 45
    const-string v9, "port"

    .line 46
    .line 47
    invoke-direct {v8, v9, v7}, Lp0;-><init>(Ljava/io/Serializable;Ljava/lang/Object;)V

    .line 48
    .line 49
    .line 50
    filled-new-array {v6, v8}, [Lp0;

    .line 51
    .line 52
    .line 53
    move-result-object v6

    .line 54
    new-instance v7, Ljava/util/LinkedHashMap;

    .line 55
    .line 56
    const/4 v8, 0x3

    .line 57
    invoke-direct {v7, v8}, Ljava/util/LinkedHashMap;-><init>(I)V

    .line 58
    .line 59
    .line 60
    const/4 v9, 0x0

    .line 61
    move v10, v9

    .line 62
    :goto_0
    if-ge v10, v2, :cond_0

    .line 63
    .line 64
    aget-object v11, v6, v10

    .line 65
    .line 66
    iget-object v12, v11, Lp0;->a:Ljava/io/Serializable;

    .line 67
    .line 68
    iget-object v11, v11, Lp0;->b:Ljava/lang/Object;

    .line 69
    .line 70
    invoke-interface {v7, v12, v11}, Ljava/util/Map;->put(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;

    .line 71
    .line 72
    .line 73
    add-int/lit8 v10, v10, 0x1

    .line 74
    .line 75
    goto :goto_0

    .line 76
    :cond_0
    invoke-direct {v5, v7}, Lf;-><init>(Ljava/util/LinkedHashMap;)V

    .line 77
    .line 78
    .line 79
    sget-object v6, Lf;->k:[Lg0;

    .line 80
    .line 81
    aget-object v7, v6, v9

    .line 82
    .line 83
    invoke-static {v8}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    .line 84
    .line 85
    .line 86
    move-result-object v9

    .line 87
    iget-object v10, v5, Lf;->c:Ld;

    .line 88
    .line 89
    invoke-virtual {v10}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 90
    .line 91
    .line 92
    invoke-virtual {v7}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 93
    .line 94
    .line 95
    iget-object v11, v10, Ln0;->a:Ljava/lang/Integer;

    .line 96
    .line 97
    iput-object v9, v10, Ln0;->a:Ljava/lang/Integer;

    .line 98
    .line 99
    invoke-virtual {v10, v7, v11, v9}, Ln0;->b(Lg0;Ljava/lang/Integer;Ljava/lang/Integer;)V

    .line 100
    .line 101
    .line 102
    aget-object v7, v6, v1

    .line 103
    .line 104
    const/4 v9, -0x1

    .line 105
    invoke-static {v9}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    .line 106
    .line 107
    .line 108
    move-result-object v9

    .line 109
    iget-object v10, v5, Lf;->d:Le;

    .line 110
    .line 111
    invoke-virtual {v10}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 112
    .line 113
    .line 114
    invoke-virtual {v7}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 115
    .line 116
    .line 117
    iget-object v11, v10, Ln0;->a:Ljava/lang/Integer;

    .line 118
    .line 119
    invoke-virtual {v10, v7, v11, v9}, Le;->c(Lg0;Ljava/lang/Integer;Ljava/lang/Integer;)Z

    .line 120
    .line 121
    .line 122
    move-result v7

    .line 123
    if-eqz v7, :cond_1

    .line 124
    .line 125
    iput-object v9, v10, Ln0;->a:Ljava/lang/Integer;

    .line 126
    .line 127
    :cond_1
    aget-object v7, v6, v1

    .line 128
    .line 129
    invoke-virtual {v10}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 130
    .line 131
    .line 132
    invoke-virtual {v7}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 133
    .line 134
    .line 135
    iget-object v9, v10, Ln0;->a:Ljava/lang/Integer;

    .line 136
    .line 137
    invoke-virtual {v10, v7, v9, v4}, Le;->c(Lg0;Ljava/lang/Integer;Ljava/lang/Integer;)Z

    .line 138
    .line 139
    .line 140
    move-result v7

    .line 141
    if-eqz v7, :cond_2

    .line 142
    .line 143
    iput-object v4, v10, Ln0;->a:Ljava/lang/Integer;

    .line 144
    .line 145
    :cond_2
    aget-object v4, v6, v2

    .line 146
    .line 147
    iget-object v7, v5, Lf;->e:Lm0;

    .line 148
    .line 149
    invoke-virtual {v7}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 150
    .line 151
    .line 152
    invoke-virtual {v4}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 153
    .line 154
    .line 155
    const-string v4, "set"

    .line 156
    .line 157
    iput-object v4, v7, Lm0;->a:Ljava/lang/Object;

    .line 158
    .line 159
    aget-object v4, v6, v8

    .line 160
    .line 161
    const-wide/high16 v11, 0x4004000000000000L    # 2.5

    .line 162
    .line 163
    invoke-static {v11, v12}, Ljava/lang/Double;->valueOf(D)Ljava/lang/Double;

    .line 164
    .line 165
    .line 166
    move-result-object v9

    .line 167
    iget-object v11, v5, Lf;->f:Li0;

    .line 168
    .line 169
    invoke-virtual {v11}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 170
    .line 171
    .line 172
    iget-object v12, v11, Li0;->b:Ljava/lang/StringBuilder;

    .line 173
    .line 174
    invoke-virtual {v4}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 175
    .line 176
    .line 177
    const-string v13, "set:"

    .line 178
    .line 179
    invoke-virtual {v12, v13}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 180
    .line 181
    .line 182
    check-cast v4, Lr0;

    .line 183
    .line 184
    iget-object v4, v4, Lr0;->c:Ljava/lang/String;

    .line 185
    .line 186
    invoke-virtual {v12, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 187
    .line 188
    .line 189
    const/16 v4, 0x3b

    .line 190
    .line 191
    invoke-virtual {v12, v4}, Ljava/lang/StringBuilder;->append(C)Ljava/lang/StringBuilder;

    .line 192
    .line 193
    .line 194
    iput-object v9, v11, Li0;->a:Ljava/lang/Number;

    .line 195
    .line 196
    aget-object v4, v6, v8

    .line 197
    .line 198
    invoke-virtual {v11, v4}, Li0;->a(Lg0;)Ljava/lang/Object;

    .line 199
    .line 200
    .line 201
    move-result-object v4

    .line 202
    check-cast v4, Ljava/lang/Number;

    .line 203
    .line 204
    invoke-virtual {v4}, Ljava/lang/Number;->doubleValue()D

    .line 205
    .line 206
    .line 207
    move-result-wide v8

    .line 208
    invoke-virtual {v0}, Ljava/util/HashMap;->size()I

    .line 209
    .line 210
    .line 211
    move-result v4

    .line 212
    invoke-virtual {v0, v3}, Ljava/util/HashMap;->get(Ljava/lang/Object;)Ljava/lang/Object;

    .line 213
    .line 214
    .line 215
    move-result-object v0

    .line 216
    check-cast v0, Ljava/lang/Integer;

    .line 217
    .line 218
    iget-object v3, v5, Lf;->a:Lv0;

    .line 219
    .line 220
    invoke-virtual {v3}, Lv0;->a()Ljava/lang/Object;

    .line 221
    .line 222
    .line 223
    move-result-object v3

    .line 224
    check-cast v3, Ljava/lang/String;

    .line 225
    .line 226
    iget-object v11, v5, Lf;->b:Lx0;

    .line 227
    .line 228
    iget-object v13, v11, Lx0;->b:Ljava/lang/Object;

    .line 229
    .line 230
    sget-object v14, Lw0;->a:Lw0;

    .line 231
    .line 232
    if-ne v13, v14, :cond_3

    .line 233
    .line 234
    iget-object v13, v11, Lx0;->a:Lc;

    .line 235
    .line 236
    invoke-virtual {v13}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 237
    .line 238
    .line 239
    const/16 v13, 0x2a

    .line 240
    .line 241
    invoke-static {v13}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    .line 242
    .line 243
    .line 244
    move-result-object v13

    .line 245
    iput-object v13, v11, Lx0;->b:Ljava/lang/Object;

    .line 246
    .line 247
    const/4 v14, 0x0

    .line 248
    iput-object v14, v11, Lx0;->a:Lc;

    .line 249
    .line 250
    :cond_3
    check-cast v13, Ljava/lang/Number;

    .line 251
    .line 252
    invoke-virtual {v13}, Ljava/lang/Number;->intValue()I

    .line 253
    .line 254
    .line 255
    move-result v11

    .line 256
    iget-object v13, v5, Lf;->j:Ljava/lang/String;

    .line 257
    .line 258
    aget-object v1, v6, v1

    .line 259
    .line 260
    invoke-virtual {v10}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 261
    .line 262
    .line 263
    invoke-virtual {v1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 264
    .line 265
    .line 266
    iget-object v1, v10, Ln0;->a:Ljava/lang/Integer;

    .line 267
    .line 268
    invoke-virtual {v1}, Ljava/lang/Number;->intValue()I

    .line 269
    .line 270
    .line 271
    move-result v1

    .line 272
    aget-object v10, v6, v2

    .line 273
    .line 274
    invoke-virtual {v7, v10}, Lm0;->a(Lg0;)Ljava/lang/Object;

    .line 275
    .line 276
    .line 277
    move-result-object v7

    .line 278
    check-cast v7, Ljava/lang/String;

    .line 279
    .line 280
    const/4 v10, 0x4

    .line 281
    aget-object v10, v6, v10

    .line 282
    .line 283
    iget-object v14, v5, Lf;->g:Ls0;

    .line 284
    .line 285
    invoke-interface {v14, v10}, Ls0;->a(Lg0;)Ljava/lang/Object;

    .line 286
    .line 287
    .line 288
    move-result-object v10

    .line 289
    check-cast v10, Ljava/lang/Number;

    .line 290
    .line 291
    invoke-virtual {v10}, Ljava/lang/Number;->intValue()I

    .line 292
    .line 293
    .line 294
    move-result v10

    .line 295
    const/4 v14, 0x5

    .line 296
    aget-object v14, v6, v14

    .line 297
    .line 298
    check-cast v14, Lr0;

    .line 299
    .line 300
    iget-object v14, v14, Lr0;->c:Ljava/lang/String;

    .line 301
    .line 302
    iget-object v15, v5, Lf;->h:Ljava/util/LinkedHashMap;

    .line 303
    .line 304
    invoke-static {v15, v14}, Le0;->b(Ljava/util/LinkedHashMap;Ljava/lang/String;)Ljava/lang/Object;

    .line 305
    .line 306
    .line 307
    move-result-object v14

    .line 308
    check-cast v14, Ljava/lang/String;

    .line 309
    .line 310
    const/4 v15, 0x6

    .line 311
    aget-object v6, v6, v15

    .line 312
    .line 313
    check-cast v6, Lr0;

    .line 314
    .line 315
    iget-object v6, v6, Lr0;->c:Ljava/lang/String;

    .line 316
    .line 317
    iget-object v5, v5, Lf;->i:Ljava/util/LinkedHashMap;

    .line 318
    .line 319
    invoke-static {v5, v6}, Le0;->b(Ljava/util/LinkedHashMap;Ljava/lang/String;)Ljava/lang/Object;

    .line 320
    .line 321
    .line 322
    move-result-object v5

    .line 323
    check-cast v5, Ljava/lang/Number;

    .line 324
    .line 325
    invoke-virtual {v5}, Ljava/lang/Number;->intValue()I

    .line 326
    .line 327
    .line 328
    move-result v5

    .line 329
    invoke-static {}, Lfx/kotlin/delegation/DelegationKt;->localDelegate()I

    .line 330
    .line 331
    .line 332
    move-result v6

    .line 333
    invoke-static {}, Lfx/kotlin/delegation/DelegationKt;->getTopLazy()Ljava/util/List;

    .line 334
    .line 335
    .line 336
    move-result-object v15

    .line 337
    invoke-interface {v15}, Ljava/util/List;->size()I

    .line 338
    .line 339
    .line 340
    move-result v15

    .line 341
    new-instance v2, Ljava/lang/StringBuilder;

    .line 342
    .line 343
    invoke-direct {v2}, Ljava/lang/StringBuilder;-><init>()V

    .line 344
    .line 345
    .line 346
    invoke-virtual {v2, v4}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 347
    .line 348
    .line 349
    invoke-virtual {v2, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 350
    .line 351
    .line 352
    const/4 v0, 0x2

    .line 353
    invoke-virtual {v2, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 354
    .line 355
    .line 356
    invoke-virtual {v2, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 357
    .line 358
    .line 359
    invoke-virtual {v2, v11}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 360
    .line 361
    .line 362
    invoke-virtual {v2, v13}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 363
    .line 364
    .line 365
    invoke-virtual {v2, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 366
    .line 367
    .line 368
    invoke-virtual {v2, v7}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 369
    .line 370
    .line 371
    invoke-virtual {v2, v8, v9}, Ljava/lang/StringBuilder;->append(D)Ljava/lang/StringBuilder;

    .line 372
    .line 373
    .line 374
    invoke-virtual {v2, v12}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 375
    .line 376
    .line 377
    invoke-virtual {v2, v10}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 378
    .line 379
    .line 380
    invoke-virtual {v2, v14}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 381
    .line 382
    .line 383
    invoke-virtual {v2, v5}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 384
    .line 385
    .line 386
    const-string v0, "renamed"

    .line 387
    .line 388
    invoke-virtual {v2, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 389
    .line 390
    .line 391
    invoke-virtual {v2, v6}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 392
    .line 393
    .line 394
    invoke-virtual {v2, v15}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 395
    .line 396
    .line 397
    invoke-virtual {v2}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 398
    .line 399
    .line 400
    move-result-object v0

    .line 401
    return-object v0
.end method
