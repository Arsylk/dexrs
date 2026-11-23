.class public final Li;
.super Ljava/lang/Object;
.source "r8-map-id-e9bcdb8ac340637d2727a43b7e410632726e1c0291696ff97215de441e72dcd6"

# interfaces
.implements Ljava/util/Iterator;


# instance fields
.field public a:I

.field public b:I

.field public c:I

.field public d:Ln;

.field public final synthetic e:Lj;


# direct methods
.method public constructor <init>(Lj;)V
    .registers 4

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 2
    .line 3
    .line 4
    iput-object p1, p0, Li;->e:Lj;

    .line 5
    .line 6
    const/4 v0, -0x1

    .line 7
    iput v0, p0, Li;->a:I

    .line 8
    .line 9
    iget-object p1, p1, Lj;->a:Ljava/lang/String;

    .line 10
    .line 11
    invoke-virtual {p1}, Ljava/lang/String;->length()I

    .line 12
    .line 13
    .line 14
    move-result p1

    .line 15
    if-ltz p1, :cond_1

    .line 16
    .line 17
    if-ltz p1, :cond_0

    .line 18
    .line 19
    const/4 p1, 0x0

    .line 20
    :cond_0
    iput p1, p0, Li;->b:I

    .line 21
    .line 22
    iput p1, p0, Li;->c:I

    .line 23
    .line 24
    return-void

    .line 25
    :cond_1
    new-instance p0, Ljava/lang/IllegalArgumentException;

    .line 26
    .line 27
    new-instance v0, Ljava/lang/StringBuilder;

    .line 28
    .line 29
    const-string v1, "Cannot coerce value to an empty range: maximum "

    .line 30
    .line 31
    invoke-direct {v0, v1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 32
    .line 33
    .line 34
    invoke-virtual {v0, p1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 35
    .line 36
    .line 37
    const-string p1, " is less than minimum 0."

    .line 38
    .line 39
    invoke-virtual {v0, p1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 40
    .line 41
    .line 42
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 43
    .line 44
    .line 45
    move-result-object p1

    .line 46
    invoke-direct {p0, p1}, Ljava/lang/IllegalArgumentException;-><init>(Ljava/lang/String;)V

    .line 47
    .line 48
    .line 49
    throw p0
.end method


# virtual methods
.method public final a()V
    .registers 13

    .line 1
    iget-object v0, p0, Li;->e:Lj;

    .line 2
    .line 3
    iget-object v1, v0, Lj;->a:Ljava/lang/String;

    .line 4
    .line 5
    iget v2, p0, Li;->c:I

    .line 6
    .line 7
    const/4 v3, 0x0

    .line 8
    const/4 v4, 0x0

    .line 9
    if-gez v2, :cond_0

    .line 10
    .line 11
    iput v4, p0, Li;->a:I

    .line 12
    .line 13
    iput-object v3, p0, Li;->d:Ln;

    .line 14
    .line 15
    return-void

    .line 16
    :cond_0
    invoke-virtual {v1}, Ljava/lang/String;->length()I

    .line 17
    .line 18
    .line 19
    move-result v5

    .line 20
    const/4 v6, -0x1

    .line 21
    const/4 v7, 0x1

    .line 22
    if-le v2, v5, :cond_1

    .line 23
    .line 24
    new-instance v0, Ln;

    .line 25
    .line 26
    iget v2, p0, Li;->b:I

    .line 27
    .line 28
    invoke-virtual {v1}, Ljava/lang/String;->length()I

    .line 29
    .line 30
    .line 31
    move-result v1

    .line 32
    sub-int/2addr v1, v7

    .line 33
    invoke-direct {v0, v2, v1, v7}, Ln;-><init>(III)V

    .line 34
    .line 35
    .line 36
    iput-object v0, p0, Li;->d:Ln;

    .line 37
    .line 38
    iput v6, p0, Li;->c:I

    .line 39
    .line 40
    goto/16 :goto_4

    .line 41
    .line 42
    :cond_1
    iget-object v0, v0, Lj;->b:Ly;

    .line 43
    .line 44
    iget v2, p0, Li;->c:I

    .line 45
    .line 46
    iget-object v0, v0, Ly;->a:Ljava/util/List;

    .line 47
    .line 48
    invoke-interface {v0}, Ljava/util/Collection;->size()I

    .line 49
    .line 50
    .line 51
    move-result v5

    .line 52
    if-ne v5, v7, :cond_4

    .line 53
    .line 54
    invoke-interface {v0}, Ljava/util/List;->size()I

    .line 55
    .line 56
    .line 57
    move-result v5

    .line 58
    if-eqz v5, :cond_3

    .line 59
    .line 60
    if-ne v5, v7, :cond_2

    .line 61
    .line 62
    invoke-interface {v0, v4}, Ljava/util/List;->get(I)Ljava/lang/Object;

    .line 63
    .line 64
    .line 65
    move-result-object v0

    .line 66
    check-cast v0, Ljava/lang/String;

    .line 67
    .line 68
    const/4 v5, 0x4

    .line 69
    invoke-static {v1, v0, v2, v5}, Lz;->c(Ljava/lang/String;Ljava/lang/String;II)I

    .line 70
    .line 71
    .line 72
    move-result v2

    .line 73
    if-ltz v2, :cond_9

    .line 74
    .line 75
    invoke-static {v2}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    .line 76
    .line 77
    .line 78
    move-result-object v2

    .line 79
    new-instance v5, Lq;

    .line 80
    .line 81
    invoke-direct {v5, v2, v0}, Lq;-><init>(Ljava/lang/Integer;Ljava/lang/Object;)V

    .line 82
    .line 83
    .line 84
    goto :goto_2

    .line 85
    :cond_2
    new-instance p0, Ljava/lang/IllegalArgumentException;

    .line 86
    .line 87
    const-string v0, "List has more than one element."

    .line 88
    .line 89
    invoke-direct {p0, v0}, Ljava/lang/IllegalArgumentException;-><init>(Ljava/lang/String;)V

    .line 90
    .line 91
    .line 92
    throw p0

    .line 93
    :cond_3
    new-instance p0, Ljava/util/NoSuchElementException;

    .line 94
    .line 95
    const-string v0, "List is empty."

    .line 96
    .line 97
    invoke-direct {p0, v0}, Ljava/util/NoSuchElementException;-><init>(Ljava/lang/String;)V

    .line 98
    .line 99
    .line 100
    throw p0

    .line 101
    :cond_4
    new-instance v5, Ln;

    .line 102
    .line 103
    if-gez v2, :cond_5

    .line 104
    .line 105
    move v2, v4

    .line 106
    :cond_5
    invoke-virtual {v1}, Ljava/lang/String;->length()I

    .line 107
    .line 108
    .line 109
    move-result v8

    .line 110
    invoke-direct {v5, v2, v8, v7}, Ln;-><init>(III)V

    .line 111
    .line 112
    .line 113
    iget v5, v5, Ln;->b:I

    .line 114
    .line 115
    if-gt v2, v5, :cond_9

    .line 116
    .line 117
    :goto_0
    invoke-interface {v0}, Ljava/lang/Iterable;->iterator()Ljava/util/Iterator;

    .line 118
    .line 119
    .line 120
    move-result-object v8

    .line 121
    :cond_6
    invoke-interface {v8}, Ljava/util/Iterator;->hasNext()Z

    .line 122
    .line 123
    .line 124
    move-result v9

    .line 125
    if-eqz v9, :cond_7

    .line 126
    .line 127
    invoke-interface {v8}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    .line 128
    .line 129
    .line 130
    move-result-object v9

    .line 131
    move-object v10, v9

    .line 132
    check-cast v10, Ljava/lang/String;

    .line 133
    .line 134
    invoke-virtual {v10}, Ljava/lang/String;->length()I

    .line 135
    .line 136
    .line 137
    move-result v11

    .line 138
    invoke-virtual {v10, v4, v1, v2, v11}, Ljava/lang/String;->regionMatches(ILjava/lang/String;II)Z

    .line 139
    .line 140
    .line 141
    move-result v10

    .line 142
    if-eqz v10, :cond_6

    .line 143
    .line 144
    goto :goto_1

    .line 145
    :cond_7
    move-object v9, v3

    .line 146
    :goto_1
    check-cast v9, Ljava/lang/String;

    .line 147
    .line 148
    if-eqz v9, :cond_8

    .line 149
    .line 150
    invoke-static {v2}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    .line 151
    .line 152
    .line 153
    move-result-object v0

    .line 154
    new-instance v5, Lq;

    .line 155
    .line 156
    invoke-direct {v5, v0, v9}, Lq;-><init>(Ljava/lang/Integer;Ljava/lang/Object;)V

    .line 157
    .line 158
    .line 159
    goto :goto_2

    .line 160
    :cond_8
    if-eq v2, v5, :cond_9

    .line 161
    .line 162
    add-int/lit8 v2, v2, 0x1

    .line 163
    .line 164
    goto :goto_0

    .line 165
    :cond_9
    move-object v5, v3

    .line 166
    :goto_2
    if-eqz v5, :cond_a

    .line 167
    .line 168
    iget-object v0, v5, Lq;->a:Ljava/lang/Integer;

    .line 169
    .line 170
    iget-object v2, v5, Lq;->b:Ljava/lang/Object;

    .line 171
    .line 172
    check-cast v2, Ljava/lang/String;

    .line 173
    .line 174
    invoke-virtual {v2}, Ljava/lang/String;->length()I

    .line 175
    .line 176
    .line 177
    move-result v2

    .line 178
    invoke-static {v2}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    .line 179
    .line 180
    .line 181
    move-result-object v2

    .line 182
    new-instance v3, Lq;

    .line 183
    .line 184
    invoke-direct {v3, v0, v2}, Lq;-><init>(Ljava/lang/Integer;Ljava/lang/Object;)V

    .line 185
    .line 186
    .line 187
    :cond_a
    if-nez v3, :cond_b

    .line 188
    .line 189
    new-instance v0, Ln;

    .line 190
    .line 191
    iget v2, p0, Li;->b:I

    .line 192
    .line 193
    invoke-virtual {v1}, Ljava/lang/String;->length()I

    .line 194
    .line 195
    .line 196
    move-result v1

    .line 197
    sub-int/2addr v1, v7

    .line 198
    invoke-direct {v0, v2, v1, v7}, Ln;-><init>(III)V

    .line 199
    .line 200
    .line 201
    iput-object v0, p0, Li;->d:Ln;

    .line 202
    .line 203
    iput v6, p0, Li;->c:I

    .line 204
    .line 205
    goto :goto_4

    .line 206
    :cond_b
    iget-object v0, v3, Lq;->a:Ljava/lang/Integer;

    .line 207
    .line 208
    invoke-virtual {v0}, Ljava/lang/Number;->intValue()I

    .line 209
    .line 210
    .line 211
    move-result v0

    .line 212
    iget-object v1, v3, Lq;->b:Ljava/lang/Object;

    .line 213
    .line 214
    check-cast v1, Ljava/lang/Number;

    .line 215
    .line 216
    invoke-virtual {v1}, Ljava/lang/Number;->intValue()I

    .line 217
    .line 218
    .line 219
    move-result v1

    .line 220
    iget v2, p0, Li;->b:I

    .line 221
    .line 222
    const/high16 v3, -0x80000000

    .line 223
    .line 224
    if-gt v0, v3, :cond_c

    .line 225
    .line 226
    sget-object v2, Ln;->d:Ln;

    .line 227
    .line 228
    goto :goto_3

    .line 229
    :cond_c
    new-instance v3, Ln;

    .line 230
    .line 231
    add-int/lit8 v5, v0, -0x1

    .line 232
    .line 233
    invoke-direct {v3, v2, v5, v7}, Ln;-><init>(III)V

    .line 234
    .line 235
    .line 236
    move-object v2, v3

    .line 237
    :goto_3
    iput-object v2, p0, Li;->d:Ln;

    .line 238
    .line 239
    add-int/2addr v0, v1

    .line 240
    iput v0, p0, Li;->b:I

    .line 241
    .line 242
    if-nez v1, :cond_d

    .line 243
    .line 244
    move v4, v7

    .line 245
    :cond_d
    add-int/2addr v0, v4

    .line 246
    iput v0, p0, Li;->c:I

    .line 247
    .line 248
    :goto_4
    iput v7, p0, Li;->a:I

    .line 249
    .line 250
    return-void
.end method

.method public final hasNext()Z
    .registers 3

    .line 1
    iget v0, p0, Li;->a:I

    .line 2
    .line 3
    const/4 v1, -0x1

    .line 4
    if-ne v0, v1, :cond_0

    .line 5
    .line 6
    invoke-virtual {p0}, Li;->a()V

    .line 7
    .line 8
    .line 9
    :cond_0
    iget p0, p0, Li;->a:I

    .line 10
    .line 11
    const/4 v0, 0x1

    .line 12
    if-ne p0, v0, :cond_1

    .line 13
    .line 14
    return v0

    .line 15
    :cond_1
    const/4 p0, 0x0

    .line 16
    return p0
.end method

.method public final next()Ljava/lang/Object;
    .registers 4

    .line 1
    iget v0, p0, Li;->a:I

    .line 2
    .line 3
    const/4 v1, -0x1

    .line 4
    if-ne v0, v1, :cond_0

    .line 5
    .line 6
    invoke-virtual {p0}, Li;->a()V

    .line 7
    .line 8
    .line 9
    :cond_0
    iget v0, p0, Li;->a:I

    .line 10
    .line 11
    if-eqz v0, :cond_1

    .line 12
    .line 13
    iget-object v0, p0, Li;->d:Ln;

    .line 14
    .line 15
    invoke-virtual {v0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 16
    .line 17
    .line 18
    const/4 v2, 0x0

    .line 19
    iput-object v2, p0, Li;->d:Ln;

    .line 20
    .line 21
    iput v1, p0, Li;->a:I

    .line 22
    .line 23
    return-object v0

    .line 24
    :cond_1
    new-instance p0, Ljava/util/NoSuchElementException;

    .line 25
    .line 26
    invoke-direct {p0}, Ljava/util/NoSuchElementException;-><init>()V

    .line 27
    .line 28
    .line 29
    throw p0
.end method

.method public final remove()V
    .registers 2

    .line 1
    new-instance p0, Ljava/lang/UnsupportedOperationException;

    .line 2
    .line 3
    const-string v0, "Operation is not supported for read-only collection"

    .line 4
    .line 5
    invoke-direct {p0, v0}, Ljava/lang/UnsupportedOperationException;-><init>(Ljava/lang/String;)V

    .line 6
    .line 7
    .line 8
    throw p0
.end method
