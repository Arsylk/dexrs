.class public final synthetic Lw0;
.super Ljava/lang/Object;
.source "r8-map-id-c36f7910e5e738832dce490d4d50e433989151838492bd7b0a401d8ae62e9110"

# interfaces
.implements Lg5;


# instance fields
.field public final synthetic b:B


# direct methods
.method public synthetic constructor <init>(B)V
    .registers 2

    .line 1
    iput-byte p1, p0, Lw0;->b:B

    .line 2
    .line 3
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 4
    .line 5
    .line 6
    return-void
.end method


# virtual methods
.method public final c(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 5

    .line 1
    iget-byte p0, p0, Lw0;->b:B

    .line 2
    .line 3
    const/4 v0, 0x0

    .line 4
    const/4 v1, 0x1

    .line 5
    packed-switch p0, :pswitch_data_0

    .line 6
    .line 7
    .line 8
    check-cast p1, Lu8;

    .line 9
    .line 10
    check-cast p2, Lj1;

    .line 11
    .line 12
    instance-of p0, p2, Lr1;

    .line 13
    .line 14
    if-eqz p0, :cond_0

    .line 15
    .line 16
    check-cast p2, Lr1;

    .line 17
    .line 18
    iget-object p0, p1, Lu8;->a:Ll1;

    .line 19
    .line 20
    invoke-virtual {p2, p0}, Lr1;->h(Ll1;)Ljava/lang/String;

    .line 21
    .line 22
    .line 23
    move-result-object p0

    .line 24
    iget-object v0, p1, Lu8;->b:[Ljava/lang/Object;

    .line 25
    .line 26
    iget v1, p1, Lu8;->d:I

    .line 27
    .line 28
    aput-object p0, v0, v1

    .line 29
    .line 30
    iget-object p0, p1, Lu8;->c:[Lr1;

    .line 31
    .line 32
    add-int/lit8 v0, v1, 0x1

    .line 33
    .line 34
    iput v0, p1, Lu8;->d:I

    .line 35
    .line 36
    aput-object p2, p0, v1

    .line 37
    .line 38
    :cond_0
    return-object p1

    .line 39
    :pswitch_0
    check-cast p1, Lr1;

    .line 40
    .line 41
    check-cast p2, Lj1;

    .line 42
    .line 43
    if-eqz p1, :cond_1

    .line 44
    .line 45
    move-object v0, p1

    .line 46
    goto :goto_0

    .line 47
    :cond_1
    instance-of p0, p2, Lr1;

    .line 48
    .line 49
    if-eqz p0, :cond_2

    .line 50
    .line 51
    move-object v0, p2

    .line 52
    check-cast v0, Lr1;

    .line 53
    .line 54
    :cond_2
    :goto_0
    return-object v0

    .line 55
    :pswitch_1
    check-cast p2, Lj1;

    .line 56
    .line 57
    instance-of p0, p2, Lr1;

    .line 58
    .line 59
    if-eqz p0, :cond_6

    .line 60
    .line 61
    instance-of p0, p1, Ljava/lang/Integer;

    .line 62
    .line 63
    if-eqz p0, :cond_3

    .line 64
    .line 65
    move-object v0, p1

    .line 66
    check-cast v0, Ljava/lang/Integer;

    .line 67
    .line 68
    :cond_3
    if-eqz v0, :cond_4

    .line 69
    .line 70
    invoke-virtual {v0}, Ljava/lang/Integer;->intValue()I

    .line 71
    .line 72
    .line 73
    move-result p0

    .line 74
    goto :goto_1

    .line 75
    :cond_4
    move p0, v1

    .line 76
    :goto_1
    if-nez p0, :cond_5

    .line 77
    .line 78
    move-object p1, p2

    .line 79
    goto :goto_2

    .line 80
    :cond_5
    add-int/2addr p0, v1

    .line 81
    invoke-static {p0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    .line 82
    .line 83
    .line 84
    move-result-object p1

    .line 85
    :cond_6
    :goto_2
    return-object p1

    .line 86
    :pswitch_2
    check-cast p1, Ljava/lang/Integer;

    .line 87
    .line 88
    invoke-virtual {p1}, Ljava/lang/Integer;->intValue()I

    .line 89
    .line 90
    .line 91
    move-result p0

    .line 92
    check-cast p2, Lj1;

    .line 93
    .line 94
    add-int/2addr p0, v1

    .line 95
    invoke-static {p0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    .line 96
    .line 97
    .line 98
    move-result-object p0

    .line 99
    return-object p0

    .line 100
    :pswitch_3
    check-cast p1, Ljava/lang/Boolean;

    .line 101
    .line 102
    invoke-virtual {p1}, Ljava/lang/Boolean;->booleanValue()Z

    .line 103
    .line 104
    .line 105
    move-result p0

    .line 106
    check-cast p2, Lj1;

    .line 107
    .line 108
    invoke-static {p0}, Ljava/lang/Boolean;->valueOf(Z)Ljava/lang/Boolean;

    .line 109
    .line 110
    .line 111
    move-result-object p0

    .line 112
    return-object p0

    .line 113
    :pswitch_4
    check-cast p1, Ll1;

    .line 114
    .line 115
    check-cast p2, Lj1;

    .line 116
    .line 117
    invoke-interface {p1, p2}, Ll1;->n(Ll1;)Ll1;

    .line 118
    .line 119
    .line 120
    move-result-object p0

    .line 121
    return-object p0

    .line 122
    :pswitch_5
    check-cast p1, Ll1;

    .line 123
    .line 124
    check-cast p2, Lj1;

    .line 125
    .line 126
    invoke-interface {p1, p2}, Ll1;->n(Ll1;)Ll1;

    .line 127
    .line 128
    .line 129
    move-result-object p0

    .line 130
    return-object p0

    .line 131
    :pswitch_6
    check-cast p1, Ll1;

    .line 132
    .line 133
    check-cast p2, Lj1;

    .line 134
    .line 135
    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 136
    .line 137
    .line 138
    invoke-virtual {p2}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 139
    .line 140
    .line 141
    invoke-interface {p2}, Lj1;->getKey()Lk1;

    .line 142
    .line 143
    .line 144
    move-result-object p0

    .line 145
    invoke-interface {p1, p0}, Ll1;->k(Lk1;)Ll1;

    .line 146
    .line 147
    .line 148
    move-result-object p0

    .line 149
    sget-object p1, Lt3;->b:Lt3;

    .line 150
    .line 151
    if-eq p0, p1, :cond_9

    .line 152
    .line 153
    sget-object v0, Lh1;->b:Lh1;

    .line 154
    .line 155
    invoke-interface {p0, v0}, Ll1;->b(Lk1;)Lj1;

    .line 156
    .line 157
    .line 158
    move-result-object v1

    .line 159
    check-cast v1, Lo1;

    .line 160
    .line 161
    if-nez v1, :cond_7

    .line 162
    .line 163
    new-instance p1, Lx0;

    .line 164
    .line 165
    invoke-direct {p1, p2, p0}, Lx0;-><init>(Lj1;Ll1;)V

    .line 166
    .line 167
    .line 168
    :goto_3
    move-object p2, p1

    .line 169
    goto :goto_4

    .line 170
    :cond_7
    invoke-interface {p0, v0}, Ll1;->k(Lk1;)Ll1;

    .line 171
    .line 172
    .line 173
    move-result-object p0

    .line 174
    if-ne p0, p1, :cond_8

    .line 175
    .line 176
    new-instance p0, Lx0;

    .line 177
    .line 178
    invoke-direct {p0, v1, p2}, Lx0;-><init>(Lj1;Ll1;)V

    .line 179
    .line 180
    .line 181
    move-object p2, p0

    .line 182
    goto :goto_4

    .line 183
    :cond_8
    new-instance p1, Lx0;

    .line 184
    .line 185
    new-instance v0, Lx0;

    .line 186
    .line 187
    invoke-direct {v0, p2, p0}, Lx0;-><init>(Lj1;Ll1;)V

    .line 188
    .line 189
    .line 190
    invoke-direct {p1, v1, v0}, Lx0;-><init>(Lj1;Ll1;)V

    .line 191
    .line 192
    .line 193
    goto :goto_3

    .line 194
    :cond_9
    :goto_4
    return-object p2

    .line 195
    :pswitch_7
    check-cast p1, Ljava/lang/String;

    .line 196
    .line 197
    check-cast p2, Lj1;

    .line 198
    .line 199
    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 200
    .line 201
    .line 202
    invoke-virtual {p2}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 203
    .line 204
    .line 205
    invoke-virtual {p1}, Ljava/lang/String;->length()I

    .line 206
    .line 207
    .line 208
    move-result p0

    .line 209
    if-nez p0, :cond_a

    .line 210
    .line 211
    invoke-virtual {p2}, Ljava/lang/Object;->toString()Ljava/lang/String;

    .line 212
    .line 213
    .line 214
    move-result-object p0

    .line 215
    goto :goto_5

    .line 216
    :cond_a
    new-instance p0, Ljava/lang/StringBuilder;

    .line 217
    .line 218
    invoke-direct {p0, p1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 219
    .line 220
    .line 221
    const-string p1, ", "

    .line 222
    .line 223
    invoke-virtual {p0, p1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 224
    .line 225
    .line 226
    invoke-virtual {p0, p2}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 227
    .line 228
    .line 229
    invoke-virtual {p0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 230
    .line 231
    .line 232
    move-result-object p0

    .line 233
    :goto_5
    return-object p0

    .line 234
    nop

    .line 235
    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_7
        :pswitch_6
        :pswitch_5
        :pswitch_4
        :pswitch_3
        :pswitch_2
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method
