.class public abstract Lf4;
.super Ljava/lang/Object;
.source "r8-map-id-c36f7910e5e738832dce490d4d50e433989151838492bd7b0a401d8ae62e9110"


# static fields
.field public static final a:I

.field public static final b:Lw5;


# direct methods
.method static constructor <clinit>()V
    .registers 2

    .line 1
    const-class v0, Ljava/lang/Throwable;

    .line 2
    .line 3
    const/4 v1, -0x1

    .line 4
    invoke-static {v0, v1}, Lf4;->b(Ljava/lang/Class;I)I

    .line 5
    .line 6
    .line 7
    move-result v0

    .line 8
    sput v0, Lf4;->a:I

    .line 9
    .line 10
    :try_start_0
    sget-boolean v0, Lh4;->a:Z

    .line 11
    .line 12
    if-eqz v0, :cond_0

    .line 13
    .line 14
    sget-object v0, Lf9;->f:Lf9;

    .line 15
    .line 16
    goto :goto_0

    .line 17
    :cond_0
    sget-object v0, Ln0;->f:Ln0;
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 18
    .line 19
    goto :goto_0

    .line 20
    :catchall_0
    sget-object v0, Lf9;->f:Lf9;

    .line 21
    .line 22
    :goto_0
    sput-object v0, Lf4;->b:Lw5;

    .line 23
    .line 24
    return-void
.end method

.method public static final a(Ljava/lang/Class;)Lc5;
    .registers 16

    .line 1
    const/4 v0, -0x1

    .line 2
    invoke-static {v0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    .line 3
    .line 4
    .line 5
    move-result-object v0

    .line 6
    const/4 v1, 0x0

    .line 7
    invoke-static {p0, v1}, Lf4;->b(Ljava/lang/Class;I)I

    .line 8
    .line 9
    .line 10
    move-result v2

    .line 11
    sget v3, Lf4;->a:I

    .line 12
    .line 13
    if-ne v3, v2, :cond_a

    .line 14
    .line 15
    invoke-virtual {p0}, Ljava/lang/Class;->getConstructors()[Ljava/lang/reflect/Constructor;

    .line 16
    .line 17
    .line 18
    move-result-object p0

    .line 19
    new-instance v2, Ljava/util/ArrayList;

    .line 20
    .line 21
    array-length v3, p0

    .line 22
    invoke-direct {v2, v3}, Ljava/util/ArrayList;-><init>(I)V

    .line 23
    .line 24
    .line 25
    array-length v3, p0

    .line 26
    move v4, v1

    .line 27
    :goto_0
    const/4 v5, 0x0

    .line 28
    if-ge v4, v3, :cond_6

    .line 29
    .line 30
    aget-object v6, p0, v4

    .line 31
    .line 32
    invoke-virtual {v6}, Ljava/lang/reflect/Constructor;->getParameterTypes()[Ljava/lang/Class;

    .line 33
    .line 34
    .line 35
    move-result-object v7

    .line 36
    array-length v8, v7

    .line 37
    const/4 v9, 0x3

    .line 38
    const/4 v10, 0x4

    .line 39
    if-eqz v8, :cond_5

    .line 40
    .line 41
    const-class v11, Ljava/lang/Throwable;

    .line 42
    .line 43
    const-class v12, Ljava/lang/String;

    .line 44
    .line 45
    const/4 v13, 0x2

    .line 46
    const/4 v14, 0x1

    .line 47
    if-eq v8, v14, :cond_2

    .line 48
    .line 49
    if-eq v8, v13, :cond_0

    .line 50
    .line 51
    new-instance v6, Lc7;

    .line 52
    .line 53
    invoke-direct {v6, v5, v0}, Lc7;-><init>(Ljava/lang/Object;Ljava/lang/Object;)V

    .line 54
    .line 55
    .line 56
    goto/16 :goto_2

    .line 57
    .line 58
    :cond_0
    aget-object v8, v7, v1

    .line 59
    .line 60
    invoke-static {v8, v12}, Lw5;->a(Ljava/lang/Object;Ljava/lang/Object;)Z

    .line 61
    .line 62
    .line 63
    move-result v8

    .line 64
    if-eqz v8, :cond_1

    .line 65
    .line 66
    aget-object v7, v7, v14

    .line 67
    .line 68
    invoke-static {v7, v11}, Lw5;->a(Ljava/lang/Object;Ljava/lang/Object;)Z

    .line 69
    .line 70
    .line 71
    move-result v7

    .line 72
    if-eqz v7, :cond_1

    .line 73
    .line 74
    new-instance v5, Ld4;

    .line 75
    .line 76
    invoke-direct {v5, v6, v1}, Ld4;-><init>(Ljava/lang/Object;B)V

    .line 77
    .line 78
    .line 79
    new-instance v6, Ld4;

    .line 80
    .line 81
    invoke-direct {v6, v5, v10}, Ld4;-><init>(Ljava/lang/Object;B)V

    .line 82
    .line 83
    .line 84
    invoke-static {v9}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    .line 85
    .line 86
    .line 87
    move-result-object v5

    .line 88
    new-instance v7, Lc7;

    .line 89
    .line 90
    invoke-direct {v7, v6, v5}, Lc7;-><init>(Ljava/lang/Object;Ljava/lang/Object;)V

    .line 91
    .line 92
    .line 93
    :goto_1
    move-object v6, v7

    .line 94
    goto :goto_2

    .line 95
    :cond_1
    new-instance v6, Lc7;

    .line 96
    .line 97
    invoke-direct {v6, v5, v0}, Lc7;-><init>(Ljava/lang/Object;Ljava/lang/Object;)V

    .line 98
    .line 99
    .line 100
    goto :goto_2

    .line 101
    :cond_2
    aget-object v7, v7, v1

    .line 102
    .line 103
    invoke-static {v7, v12}, Lw5;->a(Ljava/lang/Object;Ljava/lang/Object;)Z

    .line 104
    .line 105
    .line 106
    move-result v8

    .line 107
    if-eqz v8, :cond_3

    .line 108
    .line 109
    new-instance v5, Ld4;

    .line 110
    .line 111
    invoke-direct {v5, v6, v14}, Ld4;-><init>(Ljava/lang/Object;B)V

    .line 112
    .line 113
    .line 114
    new-instance v6, Ld4;

    .line 115
    .line 116
    invoke-direct {v6, v5, v10}, Ld4;-><init>(Ljava/lang/Object;B)V

    .line 117
    .line 118
    .line 119
    invoke-static {v13}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    .line 120
    .line 121
    .line 122
    move-result-object v5

    .line 123
    new-instance v7, Lc7;

    .line 124
    .line 125
    invoke-direct {v7, v6, v5}, Lc7;-><init>(Ljava/lang/Object;Ljava/lang/Object;)V

    .line 126
    .line 127
    .line 128
    goto :goto_1

    .line 129
    :cond_3
    invoke-static {v7, v11}, Lw5;->a(Ljava/lang/Object;Ljava/lang/Object;)Z

    .line 130
    .line 131
    .line 132
    move-result v7

    .line 133
    if-eqz v7, :cond_4

    .line 134
    .line 135
    new-instance v5, Ld4;

    .line 136
    .line 137
    invoke-direct {v5, v6, v13}, Ld4;-><init>(Ljava/lang/Object;B)V

    .line 138
    .line 139
    .line 140
    new-instance v6, Ld4;

    .line 141
    .line 142
    invoke-direct {v6, v5, v10}, Ld4;-><init>(Ljava/lang/Object;B)V

    .line 143
    .line 144
    .line 145
    invoke-static {v14}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    .line 146
    .line 147
    .line 148
    move-result-object v5

    .line 149
    new-instance v7, Lc7;

    .line 150
    .line 151
    invoke-direct {v7, v6, v5}, Lc7;-><init>(Ljava/lang/Object;Ljava/lang/Object;)V

    .line 152
    .line 153
    .line 154
    goto :goto_1

    .line 155
    :cond_4
    new-instance v6, Lc7;

    .line 156
    .line 157
    invoke-direct {v6, v5, v0}, Lc7;-><init>(Ljava/lang/Object;Ljava/lang/Object;)V

    .line 158
    .line 159
    .line 160
    goto :goto_2

    .line 161
    :cond_5
    new-instance v5, Ld4;

    .line 162
    .line 163
    invoke-direct {v5, v6, v9}, Ld4;-><init>(Ljava/lang/Object;B)V

    .line 164
    .line 165
    .line 166
    new-instance v6, Ld4;

    .line 167
    .line 168
    invoke-direct {v6, v5, v10}, Ld4;-><init>(Ljava/lang/Object;B)V

    .line 169
    .line 170
    .line 171
    invoke-static {v1}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    .line 172
    .line 173
    .line 174
    move-result-object v5

    .line 175
    new-instance v7, Lc7;

    .line 176
    .line 177
    invoke-direct {v7, v6, v5}, Lc7;-><init>(Ljava/lang/Object;Ljava/lang/Object;)V

    .line 178
    .line 179
    .line 180
    goto :goto_1

    .line 181
    :goto_2
    invoke-virtual {v2, v6}, Ljava/util/ArrayList;->add(Ljava/lang/Object;)Z

    .line 182
    .line 183
    .line 184
    add-int/lit8 v4, v4, 0x1

    .line 185
    .line 186
    goto/16 :goto_0

    .line 187
    .line 188
    :cond_6
    invoke-virtual {v2}, Ljava/util/ArrayList;->iterator()Ljava/util/Iterator;

    .line 189
    .line 190
    .line 191
    move-result-object p0

    .line 192
    invoke-interface {p0}, Ljava/util/Iterator;->hasNext()Z

    .line 193
    .line 194
    .line 195
    move-result v0

    .line 196
    if-eqz v0, :cond_9

    .line 197
    .line 198
    invoke-interface {p0}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    .line 199
    .line 200
    .line 201
    move-result-object v5

    .line 202
    invoke-interface {p0}, Ljava/util/Iterator;->hasNext()Z

    .line 203
    .line 204
    .line 205
    move-result v0

    .line 206
    if-eqz v0, :cond_9

    .line 207
    .line 208
    move-object v0, v5

    .line 209
    check-cast v0, Lc7;

    .line 210
    .line 211
    iget-object v0, v0, Lc7;->c:Ljava/lang/Object;

    .line 212
    .line 213
    check-cast v0, Ljava/lang/Number;

    .line 214
    .line 215
    invoke-virtual {v0}, Ljava/lang/Number;->intValue()I

    .line 216
    .line 217
    .line 218
    move-result v0

    .line 219
    :cond_7
    invoke-interface {p0}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    .line 220
    .line 221
    .line 222
    move-result-object v1

    .line 223
    move-object v2, v1

    .line 224
    check-cast v2, Lc7;

    .line 225
    .line 226
    iget-object v2, v2, Lc7;->c:Ljava/lang/Object;

    .line 227
    .line 228
    check-cast v2, Ljava/lang/Number;

    .line 229
    .line 230
    invoke-virtual {v2}, Ljava/lang/Number;->intValue()I

    .line 231
    .line 232
    .line 233
    move-result v2

    .line 234
    if-ge v0, v2, :cond_8

    .line 235
    .line 236
    move-object v5, v1

    .line 237
    move v0, v2

    .line 238
    :cond_8
    invoke-interface {p0}, Ljava/util/Iterator;->hasNext()Z

    .line 239
    .line 240
    .line 241
    move-result v1

    .line 242
    if-nez v1, :cond_7

    .line 243
    .line 244
    :cond_9
    check-cast v5, Lc7;

    .line 245
    .line 246
    if-eqz v5, :cond_a

    .line 247
    .line 248
    iget-object p0, v5, Lc7;->b:Ljava/lang/Object;

    .line 249
    .line 250
    check-cast p0, Lc5;

    .line 251
    .line 252
    if-eqz p0, :cond_a

    .line 253
    .line 254
    return-object p0

    .line 255
    :cond_a
    sget-object p0, Le4;->b:Le4;

    .line 256
    .line 257
    return-object p0
.end method

.method public static final b(Ljava/lang/Class;I)I
    .registers 9

    .line 1
    sget-object v0, Lh7;->a:Li7;

    .line 2
    .line 3
    invoke-virtual {v0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 4
    .line 5
    .line 6
    new-instance v0, Lk0;

    .line 7
    .line 8
    const/4 v0, 0x0

    .line 9
    move v1, v0

    .line 10
    :cond_0
    :try_start_0
    invoke-virtual {p0}, Ljava/lang/Class;->getDeclaredFields()[Ljava/lang/reflect/Field;

    .line 11
    .line 12
    .line 13
    move-result-object v2

    .line 14
    array-length v3, v2

    .line 15
    move v4, v0

    .line 16
    move v5, v4

    .line 17
    :goto_0
    if-ge v4, v3, :cond_2

    .line 18
    .line 19
    aget-object v6, v2, v4

    .line 20
    .line 21
    invoke-virtual {v6}, Ljava/lang/reflect/Field;->getModifiers()I

    .line 22
    .line 23
    .line 24
    move-result v6

    .line 25
    invoke-static {v6}, Ljava/lang/reflect/Modifier;->isStatic(I)Z

    .line 26
    .line 27
    .line 28
    move-result v6

    .line 29
    if-nez v6, :cond_1

    .line 30
    .line 31
    add-int/lit8 v5, v5, 0x1

    .line 32
    .line 33
    :cond_1
    add-int/lit8 v4, v4, 0x1

    .line 34
    .line 35
    goto :goto_0

    .line 36
    :cond_2
    add-int/2addr v1, v5

    .line 37
    invoke-virtual {p0}, Ljava/lang/Class;->getSuperclass()Ljava/lang/Class;

    .line 38
    .line 39
    .line 40
    move-result-object p0

    .line 41
    if-nez p0, :cond_0

    .line 42
    .line 43
    invoke-static {v1}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    .line 44
    .line 45
    .line 46
    move-result-object p0
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 47
    goto :goto_1

    .line 48
    :catchall_0
    move-exception p0

    .line 49
    new-instance v0, Ll7;

    .line 50
    .line 51
    invoke-direct {v0, p0}, Ll7;-><init>(Ljava/lang/Throwable;)V

    .line 52
    .line 53
    .line 54
    move-object p0, v0

    .line 55
    :goto_1
    invoke-static {p1}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    .line 56
    .line 57
    .line 58
    move-result-object p1

    .line 59
    instance-of v0, p0, Ll7;

    .line 60
    .line 61
    if-eqz v0, :cond_3

    .line 62
    .line 63
    move-object p0, p1

    .line 64
    :cond_3
    check-cast p0, Ljava/lang/Number;

    .line 65
    .line 66
    invoke-virtual {p0}, Ljava/lang/Number;->intValue()I

    .line 67
    .line 68
    .line 69
    move-result p0

    .line 70
    return p0
.end method

.method public static final c(Ljava/lang/Throwable;)Ljava/lang/Throwable;
    .registers 3

    .line 1
    instance-of v0, p0, Li1;

    .line 2
    .line 3
    if-eqz v0, :cond_1

    .line 4
    .line 5
    :try_start_0
    check-cast p0, Li1;

    .line 6
    .line 7
    invoke-interface {p0}, Li1;->a()Ljava/lang/Throwable;

    .line 8
    .line 9
    .line 10
    move-result-object p0
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 11
    goto :goto_0

    .line 12
    :catchall_0
    move-exception p0

    .line 13
    new-instance v0, Ll7;

    .line 14
    .line 15
    invoke-direct {v0, p0}, Ll7;-><init>(Ljava/lang/Throwable;)V

    .line 16
    .line 17
    .line 18
    move-object p0, v0

    .line 19
    :goto_0
    nop

    .line 20
    instance-of v0, p0, Ll7;

    .line 21
    .line 22
    if-eqz v0, :cond_0

    .line 23
    .line 24
    const/4 p0, 0x0

    .line 25
    :cond_0
    check-cast p0, Ljava/lang/Throwable;

    .line 26
    .line 27
    return-object p0

    .line 28
    :cond_1
    sget-object v0, Lf4;->b:Lw5;

    .line 29
    .line 30
    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 31
    .line 32
    .line 33
    move-result-object v1

    .line 34
    invoke-virtual {v0, v1}, Lw5;->e(Ljava/lang/Class;)Lc5;

    .line 35
    .line 36
    .line 37
    move-result-object v0

    .line 38
    invoke-interface {v0, p0}, Lc5;->d(Ljava/lang/Object;)Ljava/lang/Object;

    .line 39
    .line 40
    .line 41
    move-result-object p0

    .line 42
    check-cast p0, Ljava/lang/Throwable;

    .line 43
    .line 44
    return-object p0
.end method
