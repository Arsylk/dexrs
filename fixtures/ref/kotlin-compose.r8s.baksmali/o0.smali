.class public final synthetic Lo0;
.super Ljava/lang/Object;
.source "r8-map-id-cfa12b1cfa6a89a702474cfdabc2d0b684279175217082a2835bd280ff9faaa4"

# interfaces
.implements Lu1;


# instance fields
.field public final synthetic a:I

.field public final synthetic b:Ljava/lang/String;

.field public final synthetic c:Z

.field public final synthetic d:I


# direct methods
.method public synthetic constructor <init>(ILjava/lang/String;ZI)V
    .registers 5

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 2
    .line 3
    .line 4
    iput p1, p0, Lo0;->a:I

    .line 5
    .line 6
    iput-object p2, p0, Lo0;->b:Ljava/lang/String;

    .line 7
    .line 8
    iput-boolean p3, p0, Lo0;->c:Z

    .line 9
    .line 10
    iput p4, p0, Lo0;->d:I

    .line 11
    .line 12
    return-void
.end method


# virtual methods
.method public final f(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 5

    .line 1
    check-cast p1, Lu0;

    .line 2
    .line 3
    check-cast p2, Ljava/lang/Integer;

    .line 4
    .line 5
    iget p2, p0, Lo0;->d:I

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
    iget v0, p0, Lo0;->a:I

    .line 14
    .line 15
    iget-object v1, p0, Lo0;->b:Ljava/lang/String;

    .line 16
    .line 17
    iget-boolean p0, p0, Lo0;->c:Z

    .line 18
    .line 19
    invoke-static {v0, v1, p0, p1, p2}, Lfx/kotlin/compose/ComposeKt;->Keys(ILjava/lang/String;ZLu0;I)V

    .line 20
    .line 21
    .line 22
    sget-object p0, Ld1;->k:Ld1;

    .line 23
    .line 24
    return-object p0
.end method
