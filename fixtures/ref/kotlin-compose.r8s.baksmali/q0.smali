.class public final synthetic Lq0;
.super Ljava/lang/Object;
.source "r8-map-id-cfa12b1cfa6a89a702474cfdabc2d0b684279175217082a2835bd280ff9faaa4"

# interfaces
.implements Lu1;


# instance fields
.field public final synthetic a:Z

.field public final synthetic b:Ljava/lang/String;

.field public final synthetic c:I


# direct methods
.method public synthetic constructor <init>(ZLjava/lang/String;I)V
    .registers 4

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 2
    .line 3
    .line 4
    iput-boolean p1, p0, Lq0;->a:Z

    .line 5
    .line 6
    iput-object p2, p0, Lq0;->b:Ljava/lang/String;

    .line 7
    .line 8
    iput p3, p0, Lq0;->c:I

    .line 9
    .line 10
    return-void
.end method


# virtual methods
.method public final f(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 4

    .line 1
    check-cast p1, Lu0;

    .line 2
    .line 3
    check-cast p2, Ljava/lang/Integer;

    .line 4
    .line 5
    iget p2, p0, Lq0;->c:I

    .line 6
    .line 7
    or-int/lit8 p2, p2, 0x1

    .line 8
    .line 9
    invoke-static {p2}, Lk7;->j(I)I

    .line 10
    .line 11
    .line 12
    move-result p2

    .line 13
    iget-boolean v0, p0, Lq0;->a:Z

    .line 14
    .line 15
    iget-object p0, p0, Lq0;->b:Ljava/lang/String;

    .line 16
    .line 17
    invoke-static {v0, p0, p1, p2}, Lfx/kotlin/compose/ComposeKt;->Conditional(ZLjava/lang/String;Lu0;I)V

    .line 18
    .line 19
    .line 20
    sget-object p0, Ld1;->k:Ld1;

    .line 21
    .line 22
    return-object p0
.end method
