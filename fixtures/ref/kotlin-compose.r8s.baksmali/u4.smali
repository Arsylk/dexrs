.class public final Lu4;
.super Lx4;
.source "r8-map-id-cfa12b1cfa6a89a702474cfdabc2d0b684279175217082a2835bd280ff9faaa4"


# static fields
.field public static final d:Lu4;

.field public static final e:Lu4;


# instance fields
.field public final synthetic c:B


# direct methods
.method static synthetic constructor <clinit>()V
    .registers 4

    .line 1
    new-instance v0, Lu4;

    .line 2
    .line 3
    const/4 v1, 0x2

    .line 4
    const/4 v2, 0x0

    .line 5
    const/4 v3, 0x1

    .line 6
    invoke-direct {v0, v3, v1, v2}, Lu4;-><init>(IIB)V

    .line 7
    .line 8
    .line 9
    sput-object v0, Lu4;->d:Lu4;

    .line 10
    .line 11
    new-instance v0, Lu4;

    .line 12
    .line 13
    const/4 v1, 0x1

    .line 14
    const/4 v2, 0x1

    .line 15
    invoke-direct {v0, v1, v1, v2}, Lu4;-><init>(IIB)V

    .line 16
    .line 17
    .line 18
    sput-object v0, Lu4;->e:Lu4;

    .line 19
    .line 20
    return-void
.end method

.method public synthetic constructor <init>(IIB)V
    .registers 4

    .line 1
    iput-byte p3, p0, Lu4;->c:B

    .line 2
    .line 3
    invoke-direct {p0, p1, p2}, Lx4;-><init>(II)V

    .line 4
    .line 5
    .line 6
    return-void
.end method


# virtual methods
.method public final a(Ly4;Lb4;Lh6;La1;)V
    .registers 10

    .line 1
    iget-byte p0, p0, Lu4;->c:B

    .line 2
    .line 3
    const/4 p2, 0x0

    .line 4
    const-string p4, " for group "

    .line 5
    .line 6
    const-string v0, "Write to an invalid slot index "

    .line 7
    .line 8
    const/4 v1, 0x0

    .line 9
    packed-switch p0, :pswitch_data_0

    .line 10
    .line 11
    .line 12
    invoke-virtual {p1, v1}, Ly4;->b(I)Ljava/lang/Object;

    .line 13
    .line 14
    .line 15
    move-result-object p0

    .line 16
    invoke-virtual {p1, v1}, Ly4;->a(I)I

    .line 17
    .line 18
    .line 19
    move-result p1

    .line 20
    iget v1, p3, Lh6;->t:I

    .line 21
    .line 22
    invoke-virtual {p3, v1}, Lh6;->p(I)I

    .line 23
    .line 24
    .line 25
    move-result v2

    .line 26
    iget-object v3, p3, Lh6;->b:[I

    .line 27
    .line 28
    invoke-virtual {p3, v3, v2}, Lh6;->D([II)I

    .line 29
    .line 30
    .line 31
    move-result v2

    .line 32
    iget-object v3, p3, Lh6;->b:[I

    .line 33
    .line 34
    add-int/lit8 v4, v1, 0x1

    .line 35
    .line 36
    invoke-virtual {p3, v4}, Lh6;->p(I)I

    .line 37
    .line 38
    .line 39
    move-result v4

    .line 40
    invoke-virtual {p3, v3, v4}, Lh6;->f([II)I

    .line 41
    .line 42
    .line 43
    move-result v3

    .line 44
    add-int v4, v2, p1

    .line 45
    .line 46
    if-lt v4, v2, :cond_1

    .line 47
    .line 48
    if-ge v4, v3, :cond_1

    .line 49
    .line 50
    invoke-virtual {p3, v4}, Lh6;->g(I)I

    .line 51
    .line 52
    .line 53
    move-result p1

    .line 54
    iget-object p2, p3, Lh6;->c:[Ljava/lang/Object;

    .line 55
    .line 56
    aget-object p3, p2, p1

    .line 57
    .line 58
    aput-object p0, p2, p1

    .line 59
    .line 60
    instance-of p0, p3, Lo5;

    .line 61
    .line 62
    if-eqz p0, :cond_0

    .line 63
    .line 64
    check-cast p3, Lo5;

    .line 65
    .line 66
    invoke-virtual {p3}, Lo5;->c()V

    .line 67
    .line 68
    .line 69
    :cond_0
    return-void

    .line 70
    :cond_1
    new-instance p0, Ljava/lang/StringBuilder;

    .line 71
    .line 72
    invoke-direct {p0, v0}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 73
    .line 74
    .line 75
    invoke-virtual {p0, p1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 76
    .line 77
    .line 78
    invoke-virtual {p0, p4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 79
    .line 80
    .line 81
    invoke-virtual {p0, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 82
    .line 83
    .line 84
    invoke-virtual {p0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 85
    .line 86
    .line 87
    move-result-object p0

    .line 88
    invoke-static {p0}, Lm2;->b(Ljava/lang/String;)V

    .line 89
    .line 90
    .line 91
    throw p2

    .line 92
    :pswitch_0
    invoke-virtual {p1, v1}, Ly4;->b(I)Ljava/lang/Object;

    .line 93
    .line 94
    .line 95
    move-result-object p0

    .line 96
    const/4 v2, 0x1

    .line 97
    invoke-virtual {p1, v2}, Ly4;->b(I)Ljava/lang/Object;

    .line 98
    .line 99
    .line 100
    move-result-object v2

    .line 101
    check-cast v2, Le;

    .line 102
    .line 103
    invoke-virtual {p1, v1}, Ly4;->a(I)I

    .line 104
    .line 105
    .line 106
    move-result p1

    .line 107
    invoke-virtual {p3, v2}, Lh6;->c(Le;)I

    .line 108
    .line 109
    .line 110
    move-result v1

    .line 111
    invoke-virtual {p3, v1}, Lh6;->p(I)I

    .line 112
    .line 113
    .line 114
    move-result v2

    .line 115
    iget-object v3, p3, Lh6;->b:[I

    .line 116
    .line 117
    invoke-virtual {p3, v3, v2}, Lh6;->D([II)I

    .line 118
    .line 119
    .line 120
    move-result v2

    .line 121
    iget-object v3, p3, Lh6;->b:[I

    .line 122
    .line 123
    add-int/lit8 v4, v1, 0x1

    .line 124
    .line 125
    invoke-virtual {p3, v4}, Lh6;->p(I)I

    .line 126
    .line 127
    .line 128
    move-result v4

    .line 129
    invoke-virtual {p3, v3, v4}, Lh6;->f([II)I

    .line 130
    .line 131
    .line 132
    move-result v3

    .line 133
    add-int v4, v2, p1

    .line 134
    .line 135
    if-lt v4, v2, :cond_3

    .line 136
    .line 137
    if-ge v4, v3, :cond_3

    .line 138
    .line 139
    invoke-virtual {p3, v4}, Lh6;->g(I)I

    .line 140
    .line 141
    .line 142
    move-result p1

    .line 143
    iget-object p2, p3, Lh6;->c:[Ljava/lang/Object;

    .line 144
    .line 145
    aget-object p3, p2, p1

    .line 146
    .line 147
    aput-object p0, p2, p1

    .line 148
    .line 149
    instance-of p0, p3, Lo5;

    .line 150
    .line 151
    if-eqz p0, :cond_2

    .line 152
    .line 153
    check-cast p3, Lo5;

    .line 154
    .line 155
    invoke-virtual {p3}, Lo5;->c()V

    .line 156
    .line 157
    .line 158
    :cond_2
    return-void

    .line 159
    :cond_3
    new-instance p0, Ljava/lang/StringBuilder;

    .line 160
    .line 161
    invoke-direct {p0, v0}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 162
    .line 163
    .line 164
    invoke-virtual {p0, p1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 165
    .line 166
    .line 167
    invoke-virtual {p0, p4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 168
    .line 169
    .line 170
    invoke-virtual {p0, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 171
    .line 172
    .line 173
    invoke-virtual {p0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 174
    .line 175
    .line 176
    move-result-object p0

    .line 177
    invoke-static {p0}, Lm2;->b(Ljava/lang/String;)V

    .line 178
    .line 179
    .line 180
    throw p2

    .line 181
    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_0
    .end packed-switch
.end method

.method public final b(I)Ljava/lang/String;
    .registers 4

    .line 1
    iget-byte v0, p0, Lu4;->c:B

    .line 2
    .line 3
    const-string v1, "groupSlotIndex"

    .line 4
    .line 5
    packed-switch v0, :pswitch_data_0

    .line 6
    .line 7
    .line 8
    if-eqz p1, :cond_0

    .line 9
    .line 10
    invoke-super {p0, p1}, Lx4;->b(I)Ljava/lang/String;

    .line 11
    .line 12
    .line 13
    move-result-object v1

    .line 14
    :cond_0
    return-object v1

    .line 15
    :pswitch_0
    if-eqz p1, :cond_1

    .line 16
    .line 17
    invoke-super {p0, p1}, Lx4;->b(I)Ljava/lang/String;

    .line 18
    .line 19
    .line 20
    move-result-object v1

    .line 21
    :cond_1
    return-object v1

    .line 22
    nop

    .line 23
    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_0
    .end packed-switch
.end method

.method public final c(I)Ljava/lang/String;
    .registers 4

    .line 1
    iget-byte v0, p0, Lu4;->c:B

    .line 2
    .line 3
    const-string v1, "value"

    .line 4
    .line 5
    packed-switch v0, :pswitch_data_0

    .line 6
    .line 7
    .line 8
    if-eqz p1, :cond_0

    .line 9
    .line 10
    invoke-super {p0, p1}, Lx4;->c(I)Ljava/lang/String;

    .line 11
    .line 12
    .line 13
    move-result-object v1

    .line 14
    :cond_0
    return-object v1

    .line 15
    :pswitch_0
    if-eqz p1, :cond_2

    .line 16
    .line 17
    const/4 v0, 0x1

    .line 18
    if-ne p1, v0, :cond_1

    .line 19
    .line 20
    const-string v1, "anchor"

    .line 21
    .line 22
    goto :goto_0

    .line 23
    :cond_1
    invoke-super {p0, p1}, Lx4;->c(I)Ljava/lang/String;

    .line 24
    .line 25
    .line 26
    move-result-object v1

    .line 27
    :cond_2
    :goto_0
    return-object v1

    .line 28
    nop

    .line 29
    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_0
    .end packed-switch
.end method
