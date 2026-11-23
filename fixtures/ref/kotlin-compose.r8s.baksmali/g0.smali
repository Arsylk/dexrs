.class public final Lg0;
.super Le3;
.source "r8-map-id-cfa12b1cfa6a89a702474cfdabc2d0b684279175217082a2835bd280ff9faaa4"

# interfaces
.implements Lu1;


# static fields
.field public static final c:Lg0;

.field public static final d:Lg0;


# instance fields
.field public final synthetic b:B


# direct methods
.method static synthetic constructor <clinit>()V
    .registers 3

    .line 1
    new-instance v0, Lg0;

    .line 2
    .line 3
    const/4 v1, 0x2

    .line 4
    const/4 v2, 0x0

    .line 5
    invoke-direct {v0, v1, v2}, Lg0;-><init>(IB)V

    .line 6
    .line 7
    .line 8
    sput-object v0, Lg0;->c:Lg0;

    .line 9
    .line 10
    new-instance v0, Lg0;

    .line 11
    .line 12
    const/4 v2, 0x1

    .line 13
    invoke-direct {v0, v1, v2}, Lg0;-><init>(IB)V

    .line 14
    .line 15
    .line 16
    sput-object v0, Lg0;->d:Lg0;

    .line 17
    .line 18
    return-void
.end method

.method public synthetic constructor <init>(IB)V
    .registers 3

    .line 1
    iput-byte p2, p0, Lg0;->b:B

    .line 2
    .line 3
    invoke-direct {p0, p1}, Le3;-><init>(I)V

    .line 4
    .line 5
    .line 6
    return-void
.end method


# virtual methods
.method public final f(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 5

    .line 1
    iget-byte p0, p0, Lg0;->b:B

    .line 2
    .line 3
    const/4 v0, 0x2

    .line 4
    const-string v1, "C:Composition.kt#9igjgp"

    .line 5
    .line 6
    packed-switch p0, :pswitch_data_0

    .line 7
    .line 8
    .line 9
    check-cast p1, Lu0;

    .line 10
    .line 11
    check-cast p2, Ljava/lang/Number;

    .line 12
    .line 13
    invoke-virtual {p2}, Ljava/lang/Number;->intValue()I

    .line 14
    .line 15
    .line 16
    move-result p0

    .line 17
    check-cast p1, Lx0;

    .line 18
    .line 19
    invoke-virtual {p1, v1}, Lx0;->x(Ljava/lang/String;)V

    .line 20
    .line 21
    .line 22
    and-int/lit8 p0, p0, 0x3

    .line 23
    .line 24
    if-ne p0, v0, :cond_0

    .line 25
    .line 26
    invoke-virtual {p1}, Lx0;->p()Z

    .line 27
    .line 28
    .line 29
    move-result p0

    .line 30
    if-eqz p0, :cond_0

    .line 31
    .line 32
    invoke-virtual {p1}, Lx0;->w()V

    .line 33
    .line 34
    .line 35
    :cond_0
    sget-object p0, Ld1;->k:Ld1;

    .line 36
    .line 37
    return-object p0

    .line 38
    :pswitch_0
    check-cast p1, Lu0;

    .line 39
    .line 40
    check-cast p2, Ljava/lang/Number;

    .line 41
    .line 42
    invoke-virtual {p2}, Ljava/lang/Number;->intValue()I

    .line 43
    .line 44
    .line 45
    move-result p0

    .line 46
    check-cast p1, Lx0;

    .line 47
    .line 48
    invoke-virtual {p1, v1}, Lx0;->x(Ljava/lang/String;)V

    .line 49
    .line 50
    .line 51
    and-int/lit8 p0, p0, 0x3

    .line 52
    .line 53
    if-ne p0, v0, :cond_1

    .line 54
    .line 55
    invoke-virtual {p1}, Lx0;->p()Z

    .line 56
    .line 57
    .line 58
    move-result p0

    .line 59
    if-eqz p0, :cond_1

    .line 60
    .line 61
    invoke-virtual {p1}, Lx0;->w()V

    .line 62
    .line 63
    .line 64
    :cond_1
    sget-object p0, Ld1;->k:Ld1;

    .line 65
    .line 66
    return-object p0

    .line 67
    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_0
    .end packed-switch
.end method
