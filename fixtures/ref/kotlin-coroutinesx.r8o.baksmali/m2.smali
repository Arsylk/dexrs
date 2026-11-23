.class public final Lm2;
.super Ljava/lang/Object;
.source "r8-map-id-d7e70f5f5328aa3d107365cfdb4ad048c82b029c680380c58b027c143902cb4c"

# interfaces
.implements Lj4;


# instance fields
.field public final synthetic b:B

.field public final synthetic c:Ljava/io/Serializable;


# direct methods
.method public synthetic constructor <init>(Ljava/io/Serializable;B)V
    .registers 3

    .line 1
    iput-byte p2, p0, Lm2;->b:B

    .line 2
    .line 3
    iput-object p1, p0, Lm2;->c:Ljava/io/Serializable;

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
    .registers 4

    .line 1
    iget-byte p2, p0, Lm2;->b:B

    .line 2
    .line 3
    sget-object v0, Lc9;->a:Lc9;

    .line 4
    .line 5
    iget-object p0, p0, Lm2;->c:Ljava/io/Serializable;

    .line 6
    .line 7
    packed-switch p2, :pswitch_data_0

    .line 8
    .line 9
    .line 10
    check-cast p0, Ljava/util/ArrayList;

    .line 11
    .line 12
    invoke-virtual {p0, p1}, Ljava/util/ArrayList;->add(Ljava/lang/Object;)Z

    .line 13
    .line 14
    .line 15
    return-object v0

    .line 16
    :pswitch_0
    check-cast p0, Lg7;

    .line 17
    .line 18
    iget-object p2, p0, Lg7;->b:Ljava/lang/Object;

    .line 19
    .line 20
    check-cast p1, Ljava/lang/Number;

    .line 21
    .line 22
    invoke-virtual {p1}, Ljava/lang/Number;->intValue()I

    .line 23
    .line 24
    .line 25
    move-result p1

    .line 26
    check-cast p2, Ljava/lang/Number;

    .line 27
    .line 28
    invoke-virtual {p2}, Ljava/lang/Number;->intValue()I

    .line 29
    .line 30
    .line 31
    move-result p2

    .line 32
    add-int/2addr p2, p1

    .line 33
    new-instance p1, Ljava/lang/Integer;

    .line 34
    .line 35
    invoke-direct {p1, p2}, Ljava/lang/Integer;-><init>(I)V

    .line 36
    .line 37
    .line 38
    iput-object p1, p0, Lg7;->b:Ljava/lang/Object;

    .line 39
    .line 40
    return-object v0

    .line 41
    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_0
    .end packed-switch
.end method
