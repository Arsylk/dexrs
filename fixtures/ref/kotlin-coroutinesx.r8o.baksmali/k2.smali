.class public final Lk2;
.super Ljava/lang/Object;
.source "r8-map-id-d7e70f5f5328aa3d107365cfdb4ad048c82b029c680380c58b027c143902cb4c"

# interfaces
.implements Lj4;


# instance fields
.field public final synthetic b:B

.field public final synthetic c:Lj4;


# direct methods
.method public synthetic constructor <init>(Lj4;B)V
    .registers 3

    .line 1
    iput-byte p2, p0, Lk2;->b:B

    .line 2
    .line 3
    iput-object p1, p0, Lk2;->c:Lj4;

    .line 4
    .line 5
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 6
    .line 7
    .line 8
    return-void
.end method


# virtual methods
.method public final a(Ljava/lang/Object;Lf1;)Ljava/lang/Object;
    .registers 13

    .line 1
    iget-byte v0, p0, Lk2;->b:B

    .line 2
    .line 3
    sget-object v1, Lc9;->a:Lc9;

    .line 4
    .line 5
    iget-object v2, p0, Lk2;->c:Lj4;

    .line 6
    .line 7
    const/4 v3, 0x0

    .line 8
    const-string v4, "call to \'resume\' before \'invoke\' with coroutine"

    .line 9
    .line 10
    sget-object v5, Lx1;->b:Lx1;

    .line 11
    .line 12
    const/high16 v6, -0x80000000

    .line 13
    .line 14
    const/4 v7, 0x1

    .line 15
    packed-switch v0, :pswitch_data_0

    .line 16
    .line 17
    .line 18
    instance-of v0, p2, Lo2;

    .line 19
    .line 20
    if-eqz v0, :cond_0

    .line 21
    .line 22
    move-object v0, p2

    .line 23
    check-cast v0, Lo2;

    .line 24
    .line 25
    iget v8, v0, Lo2;->f:I

    .line 26
    .line 27
    and-int v9, v8, v6

    .line 28
    .line 29
    if-eqz v9, :cond_0

    .line 30
    .line 31
    sub-int/2addr v8, v6

    .line 32
    iput v8, v0, Lo2;->f:I

    .line 33
    .line 34
    goto :goto_0

    .line 35
    :cond_0
    new-instance v0, Lo2;

    .line 36
    .line 37
    invoke-direct {v0, p0, p2}, Lo2;-><init>(Lk2;Lf1;)V

    .line 38
    .line 39
    .line 40
    :goto_0
    iget-object p0, v0, Lo2;->e:Ljava/lang/Object;

    .line 41
    .line 42
    iget p2, v0, Lo2;->f:I

    .line 43
    .line 44
    if-eqz p2, :cond_2

    .line 45
    .line 46
    if-ne p2, v7, :cond_1

    .line 47
    .line 48
    invoke-static {p0}, Lw5;->o(Ljava/lang/Object;)V

    .line 49
    .line 50
    .line 51
    goto :goto_1

    .line 52
    :cond_1
    invoke-static {v4}, Lq;->a(Ljava/lang/String;)V

    .line 53
    .line 54
    .line 55
    move-object v1, v3

    .line 56
    goto :goto_1

    .line 57
    :cond_2
    invoke-static {p0}, Lw5;->o(Ljava/lang/Object;)V

    .line 58
    .line 59
    .line 60
    check-cast p1, Ljava/lang/Number;

    .line 61
    .line 62
    invoke-virtual {p1}, Ljava/lang/Number;->intValue()I

    .line 63
    .line 64
    .line 65
    move-result p0

    .line 66
    mul-int/lit8 p0, p0, 0xa

    .line 67
    .line 68
    new-instance p1, Ljava/lang/Integer;

    .line 69
    .line 70
    invoke-direct {p1, p0}, Ljava/lang/Integer;-><init>(I)V

    .line 71
    .line 72
    .line 73
    iput v7, v0, Lo2;->f:I

    .line 74
    .line 75
    invoke-interface {v2, p1, v0}, Lj4;->a(Ljava/lang/Object;Lf1;)Ljava/lang/Object;

    .line 76
    .line 77
    .line 78
    move-result-object p0

    .line 79
    if-ne p0, v5, :cond_3

    .line 80
    .line 81
    move-object v1, v5

    .line 82
    :cond_3
    :goto_1
    return-object v1

    .line 83
    :pswitch_0
    instance-of v0, p2, Lj2;

    .line 84
    .line 85
    if-eqz v0, :cond_4

    .line 86
    .line 87
    move-object v0, p2

    .line 88
    check-cast v0, Lj2;

    .line 89
    .line 90
    iget v8, v0, Lj2;->f:I

    .line 91
    .line 92
    and-int v9, v8, v6

    .line 93
    .line 94
    if-eqz v9, :cond_4

    .line 95
    .line 96
    sub-int/2addr v8, v6

    .line 97
    iput v8, v0, Lj2;->f:I

    .line 98
    .line 99
    goto :goto_2

    .line 100
    :cond_4
    new-instance v0, Lj2;

    .line 101
    .line 102
    invoke-direct {v0, p0, p2}, Lj2;-><init>(Lk2;Lf1;)V

    .line 103
    .line 104
    .line 105
    :goto_2
    iget-object p0, v0, Lj2;->e:Ljava/lang/Object;

    .line 106
    .line 107
    iget p2, v0, Lj2;->f:I

    .line 108
    .line 109
    if-eqz p2, :cond_6

    .line 110
    .line 111
    if-ne p2, v7, :cond_5

    .line 112
    .line 113
    invoke-static {p0}, Lw5;->o(Ljava/lang/Object;)V

    .line 114
    .line 115
    .line 116
    goto :goto_3

    .line 117
    :cond_5
    invoke-static {v4}, Lq;->a(Ljava/lang/String;)V

    .line 118
    .line 119
    .line 120
    move-object v1, v3

    .line 121
    goto :goto_3

    .line 122
    :cond_6
    invoke-static {p0}, Lw5;->o(Ljava/lang/Object;)V

    .line 123
    .line 124
    .line 125
    move-object p0, p1

    .line 126
    check-cast p0, Ljava/lang/Number;

    .line 127
    .line 128
    invoke-virtual {p0}, Ljava/lang/Number;->intValue()I

    .line 129
    .line 130
    .line 131
    move-result p0

    .line 132
    rem-int/lit8 p0, p0, 0x2

    .line 133
    .line 134
    if-ne p0, v7, :cond_7

    .line 135
    .line 136
    iput v7, v0, Lj2;->f:I

    .line 137
    .line 138
    invoke-interface {v2, p1, v0}, Lj4;->a(Ljava/lang/Object;Lf1;)Ljava/lang/Object;

    .line 139
    .line 140
    .line 141
    move-result-object p0

    .line 142
    if-ne p0, v5, :cond_7

    .line 143
    .line 144
    move-object v1, v5

    .line 145
    :cond_7
    :goto_3
    return-object v1

    .line 146
    nop

    .line 147
    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_0
    .end packed-switch
.end method
